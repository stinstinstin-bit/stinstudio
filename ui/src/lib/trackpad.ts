// The trackpad instrument's arithmetic (state/trackpad.ts plays it): brightness and loudness.

/** Brightness 0 (dark) .. 1 (open) as the strip EQ's low-pass, Hz: 300 Hz .. 20 kHz, on a log scale. */
export const brightHz = (b: number) => Math.round(300 * Math.pow(20000 / 300, Math.min(1, Math.max(0, b))));
/** Loudness from Force Touch force (1 = a plain click, 3 = a full force click) or pointer pressure. */
export function padVelocity(force: number | null, pressure: number): number {
  if (force != null && force > 0) return Math.min(1, 0.45 + 0.55 * Math.min(1, Math.max(0, (force - 1) / 2)));
  // a trackpad without Force Touch reports 0.5 for any press: a medium note
  return pressure > 0 && pressure !== 0.5 ? Math.min(1, 0.3 + 0.7 * pressure) : 0.75;
}
