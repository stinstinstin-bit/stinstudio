// The whole song as one waveform, for the bar above the timeline: how loud each moment is, worked out from what
// lies there (the audio's own peaks, the notes' starts, lengths and velocities). Pure; no sound is rendered.
import type { Clip, Id, Project } from '../api/types';

/** The loudest sample of source `id` between two seconds of it, 0..1; null while its peaks load. */
export type PeakAt = (c: Clip, from: number, to: number) => number | null;

/** `n` levels (0..1) over `span` beats of song `p`. */
export function songLevels(p: Project, span: number, n: number, peak: PeakAt): Float32Array {
  const sum = new Float32Array(n), px = n / span, spb = 60 / p.bpm;
  const pats = new Map(p.patterns.map(x => [x.id, x])), silent = new Set<Id | number>();
  p.tracks.forEach((t, i) => { if (t.muted) silent.add(i); });
  for (const c of p.clips) {
    if (c.muted || silent.has(c.track)) continue;
    const a = Math.max(0, Math.floor(c.start * px)), b = Math.min(n, Math.ceil((c.start + c.len) * px));
    if (c.kind === 'pat') {
      const pt = pats.get(c.ref); if (!pt || !(pt.len > 0)) continue;
      for (let k = Math.floor(c.offset / pt.len); k * pt.len - c.offset < c.len; k++) for (const x of pt.notes) {
        const at = k * pt.len - c.offset + x.step / 4;
        if (x.muted || x.step / 4 >= pt.len || at < 0 || at >= c.len) continue;
        const i0 = (c.start + at) * px, i1 = Math.min(b, i0 + Math.max(1.5, Math.min(x.len / 4, c.len - at) * px)), v = (x.v ?? 0.8) * 0.5;
        for (let i = Math.max(0, Math.floor(i0)); i < i1; i++) sum[i] += v * (1 - 0.6 * Math.max(0, i - i0) / (i1 - i0));
      }
    } else if (c.kind === 'audio') {
      for (let i = a; i < b; i++) sum[i] += (peak(c, (i / px - c.start + c.offset) * spb, ((i + 1) / px - c.start + c.offset) * spb) ?? 0.25) * 0.9;
    }
  }
  let top = 0;
  for (let i = 0; i < n; i++) { sum[i] = Math.sqrt(sum[i]); if (sum[i] > top) top = sum[i]; }
  if (top > 0) for (let i = 0; i < n; i++) sum[i] /= top;
  return sum;
}
