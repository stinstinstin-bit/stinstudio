// Warp map math shared by the editor and tests (mirrors crates/engine/src/dsp/warp.rs).
import type { AutoPoint } from '../api/types';
import { valueAt } from './automation';
import { t as tr } from './i18n';
import { noteName } from './pitch';

/** A time map's depth and width in its own units: beats at Length 1 bar (`v` 0 = this far back).
 *  dsp::warp stretches both with the Length, so a map keeps the speeds it was drawn with. */
export const DEPTH = 8, BAR = 4;
/** dsp::warp::BUFFER_S: seconds of input the time maps can reach back into. */
export const BUFFER_S = 16;
/** dsp::warp::LENGTH_BEATS: one pass of the maps, beats (param `len`). */
export const LENGTH_BEATS = [1, 2, 4, 8, 16];
/** Real beats per map unit for an effect's Length (1 at one bar). */
export const mapScale = (len: number | undefined) => (LENGTH_BEATS[Math.round(len ?? 2)] ?? 4) / BAR;

/** The longest name typed for a slot. */
export const SLOT_NAME_MAX = 32;
/** Whether MIDI keys pick the slots (param `keys`: Off, Switch, While held). */
export const keysOn = (params: Record<string, number>) => (params.keys ?? 0) >= 0.5;
/** The key that picks slot `k` (dsp::warp: 16 keys from First key are the time slots, the next 16 the volume slots); '' with keys off. */
export const slotKey = (params: Record<string, number>, bank: 'time' | 'vol', k: number) =>
  (keysOn(params) ? noteName(12 * Math.round(params.keylo ?? 3) + (bank === 'vol' ? 16 : 0) + k) : '');

/** Playback speed of a time map at `x` (1 = normal, 0 = stopped, −1 = reverse); the same at any Length. */
export function speedAt(pts: AutoPoint[], x: number): number {
  const e = 1e-3, a = valueAt(pts, Math.max(0, x - e)) ?? 1, b = valueAt(pts, Math.min(BAR, x + e)) ?? 1;
  return 1 + (b - a) * DEPTH / (Math.min(BAR, x + e) - Math.max(0, x - e));
}

/** "×0.50 · −12.0 st", "stop", "reverse ×1.00". */
export function speedText(v: number): string {
  if (Math.abs(v) < 0.02) return tr('c.fx.warp.stop');
  if (v < 0) return tr('c.fx.warp.reverse') + ' ×' + (-v).toFixed(2);
  const st = 12 * Math.log2(v);
  return '×' + v.toFixed(2) + (Math.abs(st) < 0.05 ? '' : ' · ' + (st > 0 ? '+' : '−') + Math.abs(st).toFixed(1) + ' st');
}
