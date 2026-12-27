// The song's key as its notes sound: mirrors `crates/engine/src/project_key.rs` (notes) and
// `music.rs` (the key profiles) for the browser preview, which has no audio to listen to.
// The app asks the engine (`projectKey`), which also hears the audio clips.
import { allFx } from './fxTree';
import type { Channel, Note, Pattern, Project, ProjectKey } from '../api/types';
import { factoryFile } from './factory';
import { loops16Of, parentMajor } from './pattern';

const MAJOR = [0.238, 0.006, 0.111, 0.006, 0.137, 0.094, 0.016, 0.214, 0.009, 0.080, 0.008, 0.081];
const MINOR = [0.220, 0.006, 0.104, 0.123, 0.019, 0.103, 0.012, 0.214, 0.062, 0.022, 0.061, 0.052];
const MIN_NOTES = 8, MIN_PITCH_CLASSES = 4, MIN_CONFIDENCE = 0.3, MARGIN = 0.08;

function pearson(x: number[], p: number[], shift: number): number {
  const mx = x.reduce((a, b) => a + b, 0) / 12, mp = p.reduce((a, b) => a + b, 0) / 12;
  let s = 0, a2 = 0, b2 = 0;
  for (let i = 0; i < 12; i++) {
    const a = x[i] - mx, b = p[(i + 12 - shift) % 12] - mp;
    s += a * b; a2 += a * a; b2 += b * b;
  }
  return a2 <= 0 || b2 <= 0 ? 0 : s / Math.sqrt(a2 * b2);
}
const norm = (c: number[]) => { const m = Math.max(...c); return m > 0 ? c.map(v => v / m) : null; };
export const keyScore = (c: number[], root: number, minor: boolean) => { const n = norm(c); return n ? pearson(n, minor ? MINOR : MAJOR, root % 12) : 0; };

/** engine `music::estimate_key` */
export function estimateKey(c: number[]): { root: number; minor: boolean; confidence: number } | null {
  const n = norm(c); if (!n) return null;
  const all = Array.from({ length: 12 }, (_, r) => [{ root: r, minor: false, score: pearson(n, MAJOR, r) }, { root: r, minor: true, score: pearson(n, MINOR, r) }]).flat()
    .sort((a, b) => b.score - a.score);
  const [best, second] = all;
  const clamp = (v: number) => Math.min(1, Math.max(0, v));
  return { root: best.root, minor: best.minor, confidence: clamp(clamp((best.score - second.score) * 10) * 0.5 + clamp(best.score) * 0.5) };
}

/** engine `project_key::mode_of`: by the scale's third. */
export const modeOf = (scale: number): boolean | null => ([1, 3, 9, 10, 11].includes(scale) ? false : [2, 4, 5, 6, 7, 8].includes(scale) ? true : null);

export function pitchClass(p: Project, ch: Channel, key: number): number | null {
  if (ch.kind !== 'sample') return ((key % 12) + 12) % 12;
  if (ch.slices?.length) return null;
  const src = p.sources.find(s => s.id === ch.source);
  const f = src ? factoryFile(src.path) : undefined;
  if (!f?.pitched) return null;
  return (((f.root + key - ch.root + (ch.sampler?.semi ?? 0)) % 12) + 12) % 12;
}

/** engine `model::played_notes`: channel loops repeat their cell across the pattern, muted notes never sound. */
export function playedNotes(pat: Pattern): Note[] {
  const steps = Math.round(pat.len * 4), loops = loops16Of(pat);
  const out: Note[] = pat.notes.filter(n => !n.muted && !loops[String(n.ch)]);
  for (const [ch, l] of Object.entries(loops)) {
    const cell = pat.notes.filter(n => !n.muted && String(n.ch) === ch && n.step < l - 1e-4);
    out.push(...cell);
    for (let k = 1; k <= Math.ceil(steps / l); k++) for (const n of cell) if (n.step + k * l < steps - 1e-4) out.push({ ...n, step: n.step + k * l });
  }
  return out;
}

const MAX_REPEATS = 256;
/** engine `project_key::note_chroma`: what playback hears — each clip's own range, audible channels only;
 *  the Rack's patterns only while the Playlist has no pattern clip at all. */
export function noteChroma(p: Project): [number[], number, number] {
  const trackSolo = p.tracks.some(t => t.solo), chans = p.channels ?? [], chanSolo = chans.some(c => c.solo);
  const audible = (ch: Channel) => !ch.mute && (!chanSolo || ch.solo);
  const w = new Array(12).fill(0);
  const seen = new Set<string>();
  const add = (pat: Pattern, notes: Note[], from: number, to: number) => {
    const plen = Math.max(pat.len, 0.25), k0 = Math.floor(from / plen), k1 = Math.min(Math.ceil(to / plen), k0 + MAX_REPEATS);
    for (let k = k0; k < k1; k++) notes.forEach((n, i) => {
      const at = k * plen + n.step / 4;
      if (at < from || at >= to) return;
      const ch = chans.find(c => c.id === n.ch);
      if (!ch || !audible(ch)) return;
      const pc = pitchClass(p, ch, n.p ?? ch.root); if (pc == null) return;
      w[pc] += Math.min(8, Math.max(0.25, n.len / 4)) * Math.max(0.05, n.v ?? 1);
      seen.add(`${pat.id}:${i}`);
    });
  };
  if (p.clips.some(c => c.kind === 'pat')) {
    for (const c of p.clips) {
      if (c.kind !== 'pat' || c.muted) continue;
      const tr = p.tracks[c.track];
      if (!tr || tr.muted || (trackSolo && !tr.solo)) continue;
      const pat = p.patterns.find(x => x.id === c.ref); if (!pat) continue;
      add(pat, playedNotes(pat), Math.max(0, c.offset), Math.max(0, c.offset) + Math.max(0, c.len));
    }
  } else for (const pat of p.patterns) add(pat, playedNotes(pat), 0, Math.max(pat.len, 0.25));
  return [w, seen.size, w.filter(v => v > 0).length];
}

/** engine `project_key::decide`, from the notes only. */
export function projectKeyFromNotes(p: Project): ProjectKey {
  const [chroma, notes, classes] = noteChroma(p);
  let current: { root: number; minor: boolean | null; scale: number } | null = null;
  if (p.key != null) current = { root: p.key % 12, minor: modeOf(p.scale ?? 1), scale: p.scale ?? 1 };
  else {
    const f = p.inserts.flatMap(allFx).find(x => x.type === 'tune' && (x.params.scale ?? 0) > 0);
    if (f) current = { root: ((Math.round(f.params.key ?? 0) % 12) + 12) % 12, minor: modeOf(f.params.scale ?? 1), scale: f.params.scale ?? 1 };
  }
  const cur = current && current.minor != null ? { root: current.root, minor: current.minor } : null;
  const none: ProjectKey = { key: null, suggestion: null, current: cur, notes, audioClips: 0 };
  if (notes < MIN_NOTES || classes < MIN_PITCH_CLASSES) return none;
  const est = estimateKey(chroma); if (!est) return none;
  const best = { root: est.root, minor: est.minor };
  let suggestion: { root: number; minor: boolean } | null = null;
  if (est.confidence >= MIN_CONFIDENCE) {
    if (!current) suggestion = best;
    else {
      // engine: the keys the set scale already is — its own, and a mode's parent major and that major's relative minor
      const keys: [number, boolean][] = current.minor != null ? [[current.root, current.minor]] : [[current.root, false], [current.root, true]];
      const up = parentMajor(current.scale);
      if (up != null) { const maj = (current.root + up) % 12; keys.push([maj, false], [(maj + 9) % 12, true]); }
      const same = keys.some(([r, m]) => r === best.root && m === best.minor);
      const fit = Math.max(...keys.map(([r, m]) => keyScore(chroma, r, m)));
      if (!same && keyScore(chroma, best.root, best.minor) - fit >= MARGIN) suggestion = best;
    }
  }
  return { key: { root: est.root, minor: est.minor, confidence: est.confidence }, suggestion, current: cur, notes, audioClips: 0 };
}
