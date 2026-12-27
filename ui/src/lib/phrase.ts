// A line of a vocal: the stretch between two pauses around a point of a recording.

/** Shorter gaps belong to the line (a breath, a stop consonant). */
const PAUSE_S = 0.3;
/** Kept around the line, so its first breath and last consonant are in. */
const EDGE_S = 0.12;

/**
 * The line around second `at` of a recording, from its waveform (`peaks`: min,max pairs spread over
 * `dur` seconds), inside `[lo, hi]`. In a pause: the next line. Null: nothing loud there.
 */
export function lineAt(peaks: ArrayLike<number>, dur: number, at: number, lo = 0, hi = dur): [number, number] | null {
  const n = peaks.length >> 1;
  if (!n || !(dur > 0) || !(hi > lo)) return null;
  const per = n / dur, clampI = (i: number) => Math.min(n - 1, Math.max(0, i));
  const i0 = clampI(Math.floor(lo * per)), i1 = clampI(Math.ceil(hi * per) - 1);
  const amp = (i: number) => Math.max(Math.abs(peaks[i * 2]), Math.abs(peaks[i * 2 + 1]));
  let top = 0;
  for (let i = i0; i <= i1; i++) top = Math.max(top, amp(i));
  if (top < 0.003) return null;
  // a room's noise lies under this, a quiet word over it
  const voiced = (i: number) => amp(i) > top * 0.07;
  const gap = Math.max(1, Math.round(PAUSE_S * per));
  let mid = Math.min(i1, Math.max(i0, Math.floor(at * per)));
  // a point inside a short gap is still in the line
  const near = (i: number) => { for (let k = 0; k < gap; k++) { if (i + k <= i1 && voiced(i + k)) return i + k; if (k < gap / 2 && i - k >= i0 && voiced(i - k)) return i - k; } return -1; };
  let hit = near(mid);
  for (; hit < 0 && mid <= i1; mid++) if (voiced(mid)) hit = mid;
  if (hit < 0) return null;
  let a = hit, b = hit;
  for (let i = hit, quiet = 0; i >= i0 && quiet < gap; i--) if (voiced(i)) { a = i; quiet = 0; } else quiet++;
  for (let i = hit, quiet = 0; i <= i1 && quiet < gap; i++) if (voiced(i)) { b = i; quiet = 0; } else quiet++;
  return [Math.max(lo, a / per - EDGE_S), Math.min(hi, (b + 1) / per + EDGE_S)];
}
