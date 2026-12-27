// Bloom window picture: what each stage is doing right now, from the engine's readings
// (crates/engine/src/dsp/bloom.rs `meter`):
// [0..12) grains playing: ±(pitch_st + 48 + back / 4 s · 0.999), negative = backwards, 0 = none;
// [12..28) resonator modes: round(midi · 10) + level (0..0.999 = −60..0 dB), 0 = none;
// [28] shimmer peak, [29] grain bus peak, [30] leveler dB, [31] duck dB.
//
// Three zones: the grain cloud (seconds back in the record × pitch, with the spray window and the
// base pitch as handles you drag), the resonator strings over a keyboard (which notes the bank is
// tuned to, lit by how hard each rings), and the shimmer's echo train (passes spaced by the loop
// time, decaying by the feedback, stepping by the interval).
import { FAMILY } from '../../lib/color';
import type { Fx } from '../../api/types';
import type { FxFrame } from '../../api/telemetry';
import { clamp } from '../../lib/format';
import { t as tr } from '../../lib/i18n';
import { NOTE_NAMES } from '../../lib/pitch';
import { bloomEff, bloomKey, SHIMMER_ST, sprayLanes, sprayRange, voicingNotes, type BloomEff } from '../../lib/bloom';
import { S } from '../../state/store';
import { MONO9, rgba, T, type Viz } from './common';

/** Stage accents: grains, resonate, shimmer. */
export const BLOOM_COLORS = [FAMILY.drums, FAMILY.melodic, FAMILY.vocals];
const M = { GRAIN0: 0, GRAINS: 12, MODE0: 12, MODES: 16, SHIM: 28, GLEVEL: 29, LEV: 30, DUCK: 31 };
const BUF_S = 4;
const TRAIL = 14;
/** Cloud pitch range, semitones from 0. */
const ST_MAX = 30;
/** Strings range: C3 … C6. */
const K0 = 48, K1 = 84;
const SCALE_KEYS: string[] = ['c.fx.bl.sc0', 'c.fx.bl.sc1', 'c.fx.bl.sc2', 'c.fx.bl.sc3', 'c.fx.bl.sc4'];
const VOICE_KEYS: string[] = ['c.fx.bl.v0', 'c.fx.bl.v1', 'c.fx.bl.v2'];
const S_SYNC = ['', '1/16', '1/8', '1/8.', '1/4', '1/4.', '1/2'];
/** A synced grain spacing in beats, as a note value (Density can halve it twice). */
const beatLabel = (b: number) => (b >= 4 ? tr('c.fx.bl.bar') : '1/' + Math.round(4 / b));
const INTERVALS = ['+12', '+7', '−12', '+24', '±12', '±12 ct', 'rev +12'];

export interface BloomGeom {
  cloud: { x: number; y: number; w: number; h: number };
  strings: { x: number; y: number; w: number; h: number };
  halo: { x: number; y: number; w: number; h: number };
}

/** Where the three zones sit (shared by drawing and hit testing). */
export function bloomGeom(W: number, H: number): BloomGeom {
  const gap = 8, top = 18, cw = Math.round(W * 0.58);
  const rx = cw + gap, rw = W - rx - gap, sh = Math.round((H - top - gap) * 0.56);
  return {
    cloud: { x: gap, y: top, w: cw - gap, h: H - top - gap },
    strings: { x: rx, y: top, w: rw, h: sh },
    halo: { x: rx, y: top + sh + 18, w: rw, h: H - top - sh - 18 - gap },
  };
}

/** Cloud axes: x = seconds back (4 s at the left, now at the right), y = semitones. */
export const cloudX = (g: BloomGeom, back: number) => g.cloud.x + g.cloud.w * (1 - clamp(back / BUF_S, 0, 1));
export const cloudBack = (g: BloomGeom, x: number) => clamp((1 - (x - g.cloud.x) / g.cloud.w) * BUF_S, 0, BUF_S);
const PAD = 10;
export const cloudY = (g: BloomGeom, st: number) => g.cloud.y + PAD + (g.cloud.h - 2 * PAD) * (0.5 - clamp(st, -ST_MAX, ST_MAX) / (2 * ST_MAX));
export const cloudSt = (g: BloomGeom, y: number) => clamp((0.5 - (y - g.cloud.y - PAD) / (g.cloud.h - 2 * PAD)) * 2 * ST_MAX, -24, 24);

/** The seconds back a new grain may start at most (spray plus the 15 ms minimum jitter). */
export const sprayEdge = (e: BloomEff) => Math.min(BUF_S, e.gSpray + 0.015);

/** What the pointer is over: the spray edge, the base pitch line, or nothing. */
export function bloomHit(fx: Fx, x: number, y: number, W: number, H: number): 'gspray' | 'gpitch' | null {
  const g = bloomGeom(W, H), c = g.cloud;
  if (x < c.x || x > c.x + c.w || y < c.y || y > c.y + c.h) return null;
  const e = bloomEff(fx.params);
  if (Math.abs(x - cloudX(g, sprayEdge(e))) < 6) return 'gspray';
  if (Math.abs(y - cloudY(g, e.gPitch)) < 6 && x > cloudX(g, sprayEdge(e)) - 4) return 'gpitch';
  return null;
}

type G = { back: number; st: number; rev: boolean };

export class BloomViz implements Viz {
  cursor = 'default';
  hover: 'gspray' | 'gpitch' | null = null;
  drag: 'gspray' | 'gpitch' | null = null;
  private seq = -1;
  private trail: G[][] = [];
  private modes = new Map<number, number>();
  private shim = 0;
  private gLevel = 0;
  private live = false;

  ingest(a: FxFrame) {
    const m = a.meters, now: G[] = [];
    for (let i = 0; i < M.GRAINS; i++) {
      const v = m[M.GRAIN0 + i];
      if (!v) continue;
      const a2 = Math.abs(v), whole = Math.floor(a2);
      now.push({ st: whole - 48, back: (a2 - whole) / 0.999 * BUF_S, rev: v < 0 });
    }
    this.trail.push(now);
    if (this.trail.length > TRAIL) this.trail.shift();
  }

  update(_fx: Fx, a: FxFrame | null) {
    if (!a || a.seq === this.seq) return false;
    this.seq = a.seq;
    const m = a.meters;
    const seen = new Set<number>();
    for (let i = 0; i < M.MODES; i++) {
      const v = m[M.MODE0 + i];
      if (!v) continue;
      const k = Math.floor(v), lvl = v - k;
      seen.add(k);
      const old = this.modes.get(k) ?? 0;
      this.modes.set(k, lvl > old ? lvl : old + (lvl - old) * 0.25);
    }
    for (const [k, v] of this.modes) if (!seen.has(k)) { const n = v * 0.75; if (n < 0.01) this.modes.delete(k); else this.modes.set(k, n); }
    this.shim += (m[M.SHIM] - this.shim) * 0.4;
    this.gLevel += (m[M.GLEVEL] - this.gLevel) * 0.4;
    this.live = true;
    return true;
  }

  draw(g: CanvasRenderingContext2D, W: number, H: number, fx: Fx) {
    const e = bloomEff(fx.params), geo = bloomGeom(W, H);
    g.fillStyle = T.viz; g.fillRect(0, 0, W, H);
    this.drawCloud(g, geo, e, fx.bypass);
    this.drawStrings(g, geo, e, fx.bypass);
    this.drawHalo(g, geo, e, fx.bypass);
    g.textAlign = 'left';
  }

  private title(g: CanvasRenderingContext2D, x: number, y: number, w: number, name: string, info: string, col: string, on: boolean) {
    g.font = MONO9; g.textAlign = 'left'; g.fillStyle = on ? col : T.vizLabel;
    g.fillText(name, x + 2, y - 6);
    g.textAlign = 'right'; g.fillStyle = T.vizLabel;
    g.fillText(on ? info : tr('c.fx.pt.off'), x + w - 2, y - 6);
    g.textAlign = 'left';
  }

  private drawCloud(g: CanvasRenderingContext2D, geo: BloomGeom, e: BloomEff, bypass: boolean) {
    const c = geo.cloud, col = bypass ? T.vizLabel : BLOOM_COLORS[0], on = e.gMix > 0 && !bypass;
    const rate = e.gBeats > 0 ? beatLabel(e.gBeats) : e.gRate.toFixed(e.gRate < 10 ? 1 : 0) + '/s';
    this.title(g, c.x, c.y, c.w, tr('c.fx.bl.grains'), (e.gHold ? tr('c.fx.bl.held') + ' · ' : '') + rate + ' · ' + Math.round(e.gSize * 1000) + ' ms', col, on);
    g.fillStyle = T.vizPanel; g.beginPath(); g.roundRect(c.x, c.y, c.w, c.h, 4); g.fill();
    g.save(); g.beginPath(); g.rect(c.x, c.y, c.w, c.h); g.clip();
    g.globalAlpha = on ? 1 : 0.4;
    // grid: octaves, seconds
    g.font = MONO9; g.lineWidth = 1;
    for (const st of [-24, -12, 0, 12, 24]) {
      const y = Math.round(cloudY(geo, st)) + 0.5;
      g.strokeStyle = st === 0 ? T.vizGrid2 : T.vizGrid; g.beginPath(); g.moveTo(c.x, y); g.lineTo(c.x + c.w, y); g.stroke();
      g.fillStyle = T.vizLabel; g.fillText((st > 0 ? '+' : st < 0 ? '−' : '') + Math.abs(st), c.x + 4, y - 3);
    }
    for (let s = 1; s < BUF_S; s++) {
      const x = Math.round(cloudX(geo, s)) + 0.5;
      g.strokeStyle = T.vizGrid; g.beginPath(); g.moveTo(x, c.y); g.lineTo(x, c.y + c.h); g.stroke();
      g.fillStyle = T.vizLabel; g.fillText(s + ' s', x + 3, c.y + c.h - 4);
    }
    g.textAlign = 'right'; g.fillText(tr('c.fx.bl.now'), c.x + c.w - 4, c.y + c.h - 4); g.textAlign = 'left';
    // the spray window: where new grains start, in time and (per lane) in pitch
    const edge = sprayEdge(e), x0 = cloudX(geo, edge), x1 = c.x + c.w;
    const lanes = sprayLanes(e.gPmode, e.gPspray), range = sprayRange(e.gPmode, e.gPspray);
    lanes.forEach((off, i) => {
      const p = i === 0 ? 1 - (lanes.length > 1 ? e.gPspray : 0) : e.gPspray / (lanes.length - 1);
      const st = e.gPitch + off;
      if (Math.abs(st) > ST_MAX) return;
      const yc = cloudY(geo, st), hh = Math.max(5, Math.abs(cloudY(geo, st + range) - yc) + 4);
      g.fillStyle = rgba(col, 0.05 + 0.22 * p);
      g.fillRect(x0, yc - hh, x1 - x0, hh * 2);
    });
    // trails, then the grains playing now (backwards ones lean left)
    this.trail.forEach((frame, fi) => {
      const a = (fi + 1) / this.trail.length, last = fi === this.trail.length - 1;
      for (const gr of frame) {
        const x = cloudX(geo, gr.back), y = cloudY(geo, gr.st);
        g.fillStyle = rgba(gr.rev ? BLOOM_COLORS[2] : col, last ? 0.95 : 0.12 * a);
        g.beginPath(); g.arc(x, y, last ? 3 : 2, 0, Math.PI * 2); g.fill();
        if (last && gr.rev) { g.strokeStyle = rgba(BLOOM_COLORS[2], 0.8); g.beginPath(); g.moveTo(x - 3, y); g.lineTo(x - 10, y); g.stroke(); }
      }
    });
    // handles: the spray edge and the base pitch
    const hot = (k: 'gspray' | 'gpitch') => this.hover === k || this.drag === k;
    g.strokeStyle = rgba(col, hot('gspray') ? 1 : 0.6); g.lineWidth = hot('gspray') ? 2 : 1.25;
    g.beginPath(); g.moveTo(Math.round(x0) + 0.5, c.y); g.lineTo(Math.round(x0) + 0.5, c.y + c.h); g.stroke();
    const yp = Math.round(cloudY(geo, e.gPitch)) + 0.5;
    g.strokeStyle = rgba(col, hot('gpitch') ? 1 : 0.7); g.lineWidth = hot('gpitch') ? 2 : 1.25;
    g.beginPath(); g.moveTo(x0, yp); g.lineTo(x1, yp); g.stroke();
    g.fillStyle = col; g.font = MONO9;
    const sprayTxt = edge < 1 ? Math.round(edge * 1000) + ' ms' : edge.toFixed(2) + ' s';
    g.textAlign = x0 > c.x + 60 ? 'right' : 'left';
    g.fillText(sprayTxt, x0 + (g.textAlign === 'right' ? -4 : 4), c.y + 11);
    g.textAlign = 'right';
    g.fillText((e.gPitch > 0 ? '+' : e.gPitch < 0 ? '−' : '') + Math.abs(Math.round(e.gPitch)) + ' st', x1 - 4, yp - 4);
    g.textAlign = 'left';
    g.restore();
  }

  private drawStrings(g: CanvasRenderingContext2D, geo: BloomGeom, e: BloomEff, bypass: boolean) {
    const s = geo.strings, col = bypass ? T.vizLabel : BLOOM_COLORS[1], on = e.rMix > 0 && !bypass;
    const k = bloomKey(e, S.project.key, S.project.scale ?? 1);
    const keyTxt = k.none ? tr('c.fx.bl.noKey') : NOTE_NAMES[k.key] + ' ' + tr(SCALE_KEYS[k.scale] as never) + (k.fromSong ? ' · ' + tr('c.fx.bl.song') : '');
    this.title(g, s.x, s.y, s.w, tr('c.fx.bl.resonate'), keyTxt, col, on);
    g.fillStyle = T.vizPanel; g.beginPath(); g.roundRect(s.x, s.y, s.w, s.h, 4); g.fill();
    g.save(); g.beginPath(); g.rect(s.x, s.y, s.w, s.h); g.clip();
    g.globalAlpha = on ? 1 : 0.4;
    const kbH = 18, kbY = s.y + s.h - kbH - 4, span = K1 - K0 + 1, kw = (s.w - 8) / span;
    const xm = (m: number) => s.x + 4 + (m - K0 + 0.5) * kw;
    const mask = k.none ? 0xfff : [0xfff, 0xab5, 0x5ad, 0x295, 0x4a9][k.scale] ?? 0xfff;
    const voiced = new Set(voicingNotes(k.key, k.scale, e.rVoice, k.none));
    // keys: in-scale keys tinted, voiced ones lit
    for (let m = K0; m <= K1; m++) {
      const pc = m % 12, black = [1, 3, 6, 8, 10].includes(pc);
      const inScale = (mask & (1 << ((pc - (k.none ? 0 : k.key) + 12) % 12))) !== 0;
      const x = s.x + 4 + (m - K0) * kw;
      g.fillStyle = voiced.has(m) ? rgba(col, 0.85) : inScale ? rgba(col, black ? 0.18 : 0.26) : (black ? T.vizGrid : T.vizGrid2);
      g.fillRect(x + 0.5, black ? kbY : kbY + 4, kw - 1, black ? kbH - 4 : kbH - 4);
      if (pc === 0) { g.fillStyle = T.vizLabel; g.font = MONO9; g.fillText('C' + (Math.floor(m / 12) - 1), x + 1, kbY - 3); }
    }
    // strings: one line per mode, at its pitch (partials of bells sit between keys), as tall as it rings
    const top = s.y + 18, h = kbY - 14 - top;
    const ghost = !this.live || this.modes.size === 0;
    if (ghost) for (const m of voiced) {
      g.strokeStyle = rgba(col, 0.3); g.lineWidth = 1;
      g.beginPath(); g.moveTo(xm(m), kbY - 12); g.lineTo(xm(m), top + h * 0.6); g.stroke();
    }
    for (const [k10, lvl] of this.modes) {
      const m = k10 / 10; if (m < K0 - 0.5 || m > K1 + 0.5) continue;
      const x = xm(m), y = kbY - 12 - h * lvl;
      const grd = g.createLinearGradient(x, kbY - 12, x, y);
      grd.addColorStop(0, rgba(col, 0.15)); grd.addColorStop(1, rgba(col, 0.95));
      g.strokeStyle = grd; g.lineWidth = Math.abs(m - Math.round(m)) < 0.05 ? 2 : 1;
      g.beginPath(); g.moveTo(x, kbY - 12); g.lineTo(x, y); g.stroke();
    }
    g.font = MONO9; g.fillStyle = T.vizLabel; g.textAlign = 'right';
    const decay = e.rDecay < 1 ? Math.round(e.rDecay * 1000) + ' ms' : e.rDecay.toFixed(1) + ' s';
    g.fillText(tr(VOICE_KEYS[e.rVoice] as never) + ' · ' + decay + (e.rInharm > 0.4 ? ' · ' + tr(e.rInharm > 0.75 ? 'c.fx.bl.metal' : 'c.fx.bl.bell') : ''), s.x + s.w - 4, s.y + 12);
    g.textAlign = 'left';
    g.restore();
  }

  private drawHalo(g: CanvasRenderingContext2D, geo: BloomGeom, e: BloomEff, bypass: boolean) {
    const h = geo.halo, col = bypass ? T.vizLabel : BLOOM_COLORS[2], on = e.sMix > 0 && !bypass;
    const time = e.sBeats > 0 ? S_SYNC[[0, 0.25, 0.5, 0.75, 1, 1.5, 2].indexOf(e.sBeats)] : Math.round(e.sTime * 1000) + ' ms';
    this.title(g, h.x, h.y, h.w, tr('c.fx.bl.shimmer'), INTERVALS[e.sPitch] + ' · ' + time + ' · ' + tr('c.fx.bl.fbDiff', { fb: Math.round(e.sFb * 100), d: Math.round(e.sDiff * 100) }), col, on);
    g.fillStyle = T.vizPanel; g.beginPath(); g.roundRect(h.x, h.y, h.w, h.h, 4); g.fill();
    g.save(); g.beginPath(); g.rect(h.x, h.y, h.w, h.h); g.clip();
    g.globalAlpha = on ? 1 : 0.4;
    // passes: spaced by the loop time, each fb quieter, each shifted by interval × amount
    const passes = 10, base = h.y + h.h - 8, span = h.h - 16;
    const live = this.live ? clamp(0.35 + this.shim * 3, 0.35, 1) : 0.8;
    const st = SHIMMER_ST[e.sPitch] * e.sAmt;
    const dual = e.sPitch === 4;
    for (let k = 0; k < passes; k++) {
      const amp = e.sFb ** k, x = h.x + 10 + (h.w - 20) * k / (passes - 1);
      for (const sign of dual ? [1, -1] : [1]) {
        const shift = clamp((st * k * sign) / 36, -1, 1);
        const y = base - span * (0.5 + shift * 0.5);
        const r = 2 + 6 * e.sDiff * Math.min(1, k / 3);
        g.fillStyle = rgba(col, clamp(amp, 0.04, 1) * live * (dual ? 0.7 : 1));
        g.beginPath(); g.ellipse(x, y, r * (1 + e.sDiff), Math.max(1.5, r * 0.6), 0, 0, Math.PI * 2); g.fill();
      }
    }
    g.restore();
  }
}
