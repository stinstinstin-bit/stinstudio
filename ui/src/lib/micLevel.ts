// What a few seconds of the loudest line say about the microphone's level.

/** Where the loudest line should peak: room for a shout, far above the noise. */
export const TARGET_DB = -9;
export type LevelVerdict = { kind: 'none' } | { kind: 'good' } | { kind: 'low' | 'high'; change: number };

/** `peak`: the loudest sample heard, linear (1 = the most the microphone can deliver). */
export function judgeLevel(peak: number): LevelVerdict {
  const db = 20 * Math.log10(Math.max(peak, 1e-6));
  if (db < -50) return { kind: 'none' };
  // at the top the real peak is unknown: well down, then another check
  if (db > -0.5) return { kind: 'high', change: -10 };
  if (db > -4 || db < -18) return { kind: db > -4 ? 'high' : 'low', change: Math.round((TARGET_DB - db) * 10) / 10 };
  return { kind: 'good' };
}
