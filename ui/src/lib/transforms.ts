// The TypeScript mirror of `crates/engine/src/transform.rs`: the MockBackend applies
// the same seeded, deterministic note transforms as the engine, bit for bit (same
// splitmix64, same rounding), so browser demos and engine-driven sessions agree.
import type { Note, TransformSelect, TransformVerb } from '../api/types';
import { scaleMask } from './pattern';

/** splitmix64 — the engine's PRNG; keep identical to the Rust implementation. */
export class SplitMix64 {
  private s: bigint;
  private static readonly GOLDEN = 0x9e3779b97f4a7c15n;
  private static readonly M1 = 0xbf58476d1ce4e5b9n;
  private static readonly M2 = 0x94d049bb133111ebn;

  constructor(seed = 0) { this.s = BigInt(Math.max(0, Math.floor(seed))) + SplitMix64.GOLDEN; }
  next(): bigint {
    this.s = (this.s + SplitMix64.GOLDEN) & 0xffff_ffff_ffff_ffffn;
    let z = this.s;
    z = ((z ^ (z >> 30n)) * SplitMix64.M1) & 0xffff_ffff_ffff_ffffn;
    z = ((z ^ (z >> 27n)) * SplitMix64.M2) & 0xffff_ffff_ffff_ffffn;
    return z ^ (z >> 31n);
  }
  /** Uniform −1..1 (the engine computes this in f32: round where it rounds). */
  pm1(): number { return Math.fround(Math.fround(Number(this.next() >> 11n) / 2 ** 53) * 2 - 1); }
  unit(): number { return Math.fround(Number(this.next() >> 11n) / 2 ** 53); }
  below(n: number): number { return Number(this.next() % BigInt(n)); }
}

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));

/** Shape value 0..1 at cycle position `f` 0..1; `rand01` is the `random` shape's per-cycle
 * draw. The engine (`transform.rs` `lfo_at`) runs the same curves; the automation LFO tool
 * (`lib/lfo.ts`) draws its envelope points with them too. */
export function lfoShapeAt(shape: string, f: number, rand01 = 0): number {
  switch (shape) {
    case 'sine': return Math.fround(0.5 - 0.5 * Math.cos(2 * Math.PI * f));
    case 'tri': return Math.fround(f < 0.5 ? 2 * f : 2 - 2 * f);
    case 'sawUp': return Math.fround(f);
    case 'sawDown': return Math.fround(1 - f);
    case 'square': return f < 0.5 ? 1 : 0;
    case 'random': return rand01;
    default: return Math.fround(f);
  }
}

// ---------------------------------------------------------------------------
// chord tools — the mirror of transform.rs's chord tables and helpers
// ---------------------------------------------------------------------------

/** The stampable chord types in picker order: `[id, semitone intervals from the root]`.
 * The engine pins the same table (`CHORD_TYPES` in transform.rs) and the golden tests
 * assert the same voicings on both sides. */
export const CHORD_TYPES: [string, number[]][] = [
  ['maj', [0, 4, 7]],
  ['min', [0, 3, 7]],
  ['dim', [0, 3, 6]],
  ['aug', [0, 4, 8]],
  ['sus2', [0, 2, 7]],
  ['sus4', [0, 5, 7]],
  ['7', [0, 4, 7, 10]],
  ['maj7', [0, 4, 7, 11]],
  ['min7', [0, 3, 7, 10]],
  ['9', [0, 4, 7, 10, 14]],
  ['add9', [0, 4, 7, 14]],
  ['maj9', [0, 4, 7, 11, 14]],
  ['min9', [0, 3, 7, 10, 14]],
  ['6', [0, 4, 7, 9]],
  ['m6', [0, 3, 7, 9]],
  ['dim7', [0, 3, 6, 9]],
  ['m7b5', [0, 3, 6, 10]],
  ['5', [0, 7]],
];

const CHORD_SUFFIX: Record<string, string> = {
  maj: '', min: 'm', dim: '°', aug: '+', sus2: 'sus2', sus4: 'sus4', 7: '7', maj7: 'maj7',
  min7: 'm7', 9: '9', add9: 'add9', maj9: 'maj9', min9: 'm9', 6: '6', m6: 'm6', dim7: '°7',
  m7b5: 'm7♭5', 5: '5',
};

/** Harmony types the `chord` verb can spell; the stamp picker's exotic types stay stamp-only. */
export const HARMONY_TYPES = ['diatonic', 'maj', 'min', '7', 'maj7', 'min7'];

/** Progression templates: one diatonic 7th chord per bar, as scale-degree indices. */
export const PROGRESSION_TEMPLATES: [string, number[]][] = [
  ['pop', [0, 4, 5, 3]],               // I V vi IV
  ['pop2', [5, 3, 0, 4]],              // vi IV I V
  ['minloop', [0, 5, 2, 6]],           // i VI III VII
  ['trap', [0, 3, 5, 4]],              // i iv VI v
  ['iivI', [1, 4, 0]],                 // ii V I
  ['doowop', [0, 5, 3, 4]],            // I vi IV V
  ['andalusian', [0, 6, 5, 4]],        // i VII VI v
  ['blues', [0, 3, 4]],                // i iv v
  ['canon', [0, 4, 5, 2, 3, 0, 3, 4]], // 8-bar canon cycle
];

const NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];

/** Absolute pitches of a chord rooted at `root` (MIDI), rotated `inversion` times (each
 * rotation lifts the lowest voice an octave, clamped to the last inversion), ascending.
 * `null` for an unknown type or a root pushing the top voice past MIDI 127. */
export function chordPitches(root: number, typeId: string, inversion = 0): number[] | null {
  const t = CHORD_TYPES.find(([id]) => id === typeId);
  if (!t || !Number.isInteger(root) || root < 0) return null;
  const p = t[1].map(v => root + v);
  for (let k = 0; k < Math.min(inversion, t[1].length - 1); k++) {
    let lo = 0;
    p.forEach((v, i) => { if (v < p[lo]) lo = i; });
    p[lo] += 12;
  }
  // the limit is checked after rotating: lifting a voice can push the top past 127
  if (p.some(v => v > 127)) return null;
  return p.sort((a, b) => a - b);
}

/** The chord a pitch set spells, bass-first: the lowest note's pitch class is tried as
 * the root first, so a root-position C6 is "C6", never "Am7". Unknown sets → "X?". */
export function chordName(pitches: number[]): string {
  if (!pitches.length) return '?';
  const bass = ((Math.min(...pitches) % 12) + 12) % 12;
  const pcs = [...new Set(pitches.map(p => ((p % 12) + 12) % 12))].sort((a, b) => a - b);
  for (const pc of [bass, ...pcs.filter(pc => pc !== bass)]) {
    const rel = pcs.map(p => (p - pc + 12) % 12).sort((a, b) => a - b).join(',');
    for (const [id, iv] of CHORD_TYPES) {
      const sig = [...new Set(iv.map(v => v % 12))].sort((a, b) => a - b).join(',');
      if (rel === sig) return NOTE_NAMES[pc] + CHORD_SUFFIX[id];
    }
  }
  return NOTE_NAMES[bass] + '?';
}

/** The scale's semitone offsets from the key, ascending (the set bits of the mask). */
function scaleOffsets(scale: number): number[] {
  const mask = scaleMask(scale);
  const out: number[] = [];
  for (let k = 0; k < 12; k++) if (mask & (1 << k)) out.push(k);
  return out;
}

/** The diatonic stack on scale degree `deg` — degrees deg, deg+2, deg+4 (+deg+6 for a
 * seventh) — as semitones above the key, octave-wrapped. */
function diatonicStack(scale: number, deg: number, seventh: boolean): number[] {
  const offs = scaleOffsets(scale);
  const n = offs.length;
  return (seventh ? [0, 2, 4, 6] : [0, 2, 4]).map(i => {
    const k = deg + i;
    return offs[k % n] + 12 * Math.floor(k / n);
  });
}

/** Expand a progression mode into per-bar scale degrees: a named template cycles, or
 * `chance` walks ±2 degrees from a seeded random start. `null` for an unknown id. */
export function progressionDegrees(mode: string, bars: number, seed: number, scaleDegrees: number): number[] | null {
  const n = scaleDegrees;
  if (mode === 'chance') {
    const rng = new SplitMix64(seed);
    let d = rng.below(n);
    const out: number[] = [];
    for (let b = 0; b < bars; b++) {
      out.push(d);
      d = (d + rng.below(5) + n - 2) % Math.max(1, n);
    }
    return out;
  }
  const t = PROGRESSION_TEMPLATES.find(([id]) => id === mode);
  return t ? Array.from({ length: bars }, (_, b) => t[1][b % t[1].length]) : null;
}

/** The engine's `transform::snap_midi` (`pitch::snap` within MIDI keys): nearest
 * in-scale key in 0..=127, ties keep the lower note. */
export function snapMidi(m: number, key: number, mask: number): number {
  const base = Math.round(m);
  let best: number | null = null, bd = Infinity;
  for (let d = -11; d <= 11; d++) {
    const n = base + d;
    if (n < 0 || n > 127) continue;
    const pc = ((n - key) % 12 + 12) % 12;
    if (mask & (1 << pc)) {
      const dist = Math.abs(n - m);
      if (dist < bd) { bd = dist; best = n; }
    }
  }
  return Math.min(127, Math.max(0, best ?? base));
}

export function euclideanOnsets(k: number, n: number, rotate: number): boolean[] {
  k = Math.max(1, k); n = Math.max(1, n);
  return Array.from({ length: n }, (_, i) => {
    const slot = ((i + rotate) % n + n) % n;
    return (slot * k) % n < k;
  });
}

/** The arpeggiator's directions and the shortest chop piece / arpeggio step (a 64th), as the engine's. */
export const ARP_MODES = ['up', 'down', 'upDown', 'random'] as const;
export const MIN_PIECE = 0.25;
/** At most this many notes from one chop or arpeggio (the engine's bound). */
const MAX_MADE = 20000;

/** Notes chop, glue and the arpeggiator leave as they are: step triggers and slide notes (engine `untouched`). */
const isTrig = (n: Note) => n.trig === true || n.slide === true;
const f = Math.fround;
/** Notes the arpeggiator leaves as they are: those plus muted ones (engine `arp_kept`). */
const arpKept = (n: Note) => isTrig(n) || n.muted === true;

/** How many notes `chop` makes (the engine's `chop_count`). */
function chopCount(notes: readonly Note[], len: number): number {
  const l = f(Math.max(MIN_PIECE, len));
  return notes.reduce((s, n) => s + (isTrig(n) || n.len <= f(l + f(1e-4)) ? 1 : Math.ceil(f(f(n.len - f(1e-4)) / l))), 0);
}

/** FL's chop (engine `transform::chop`). */
function chopNotes(notes: Note[], len: number): Note[] {
  const l = f(Math.max(MIN_PIECE, len));
  const out: Note[] = [];
  for (const n of notes) {
    if (isTrig(n) || n.len <= f(l + f(1e-4))) { out.push(n); continue; }
    const end = f(n.step + n.len);
    for (let k = 0, s = n.step; s < f(end - f(1e-4)); k++, s = f(n.step + f(k * l))) out.push({ ...n, step: s, len: Math.min(f(end - s), l) });
  }
  return out;
}

/** FL's glue (engine `transform::glue`): notes keep their order, joined ones drop out. */
function glueNotes(notes: Note[], roots: { id: number; root: number }[]): Note[] {
  const key = (n: Note) => n.p ?? roots.find(r => r.id === n.ch)?.root ?? 60;
  const order = notes.map((_, i) => i).filter(i => !isTrig(notes[i]))
    .sort((a, b) => notes[a].ch - notes[b].ch || key(notes[a]) - key(notes[b]) || notes[a].step - notes[b].step || a - b);
  const out = notes.map(n => ({ ...n }));
  const gone = new Set<number>();
  let cur = -1;
  for (const j of order) {
    const c = out[cur];
    // only notes of equal mute state join (engine `glue`)
    if (cur >= 0 && c.ch === out[j].ch && key(c) === key(out[j]) && !!c.muted === !!out[j].muted && out[j].step <= f(f(c.step + c.len) + f(1e-3))) {
      const end = Math.max(f(c.step + c.len), f(out[j].step + out[j].len));
      c.len = f(end - c.step);
      gone.add(j);
    } else cur = j;
  }
  return out.filter((_, i) => !gone.has(i));
}

/** Held notes grouped by (channel, start), the groups in that order (engine `arp_groups`). */
function arpGroups(notes: readonly Note[]): number[][] {
  const groups = new Map<string, number[]>();
  notes.forEach((n, i) => {
    if (arpKept(n)) return;
    const k = `${n.ch}:${n.step}`;
    const g = groups.get(k); if (g) g.push(i); else groups.set(k, [i]);
  });
  return [...groups.entries()].sort(([a], [b]) => {
    const [ca, sa] = a.split(':').map(Number), [cb, sb] = b.split(':').map(Number);
    return ca - cb || sa - sb;
  }).map(([, g]) => g);
}

function arpCount(notes: readonly Note[], rate: number): number {
  const r = f(Math.max(MIN_PIECE, rate));
  return arpGroups(notes).reduce((s, g) => s + Math.ceil(f(Math.max(...g.map(i => notes[i].len)) / r)), 0) + notes.filter(arpKept).length;
}

/** FL's arpeggiator (engine `transform::arpeggiate`). */
function arpeggiateNotes(notes: Note[], roots: { id: number; root: number }[], mode: string, rate: number, gate: number, octaves: number, rng: SplitMix64): Note[] {
  const r = f(Math.max(MIN_PIECE, rate)), gt = f(Math.min(1, Math.max(0.05, gate)));
  const key = (n: Note) => n.p ?? roots.find(x => x.id === n.ch)?.root ?? 60;
  const out: Note[] = notes.filter(arpKept).map(n => ({ ...n }));
  for (const g of arpGroups(notes)) {
    const keys = [...new Set(g.map(i => key(notes[i])))].sort((a, b) => a - b);
    let up: [number, number][] = [];
    for (let o = 0; o < Math.min(4, Math.max(1, octaves)); o++) keys.forEach((k, j) => { if (k + 12 * o <= 127) up.push([k + 12 * o, j]); });
    const cycle = mode === 'down' ? up.reverse() : mode === 'upDown' && up.length > 2 ? [...up, ...up.slice(1, -1).reverse()] : up;
    if (!cycle.length) continue;
    const from = keys.map(k => g.map(i => notes[i]).find(n => key(n) === k) ?? notes[g[0]]);
    // the group's syllable, resolved before any pitch ordering (`from` is
    // ordered by key): the onset slice may otherwise be an unlabelled note
    const syllable = g.map(i => notes[i].lyric).find(l => l != null);
    const first = notes[g[0]], start = first.step;
    const end = f(start + Math.max(...g.map(i => notes[i].len)));
    const len = f(r * gt);
    for (let i = 0, t = start; t < f(end - f(1e-4)); i++, t = f(start + f(i * r))) {
      const [p, j] = mode === 'random' ? cycle[rng.below(cycle.length)] : cycle[i % cycle.length];
      const v = from[j].v ?? 1, pan = from[j].pan ?? 0, mch = from[j].mch ?? 0;
      // the first slice sings the group's syllable; the rest carry it
      // (engine transform.rs arpeggiate)
      const lyric = i === 0 ? syllable : undefined;
      // each slice on its key's note's MIDI channel
      out.push({ ch: first.ch, step: t, len: Math.min(len, f(end - t)), p, ...(v !== 1 ? { v } : {}), trig: false, ...(pan ? { pan } : {}), ...(lyric ? { lyric } : {}), ...(mch ? { mch } : {}) });
    }
    up = [];
  }
  return out;
}

/** The notes a selection names (null = all), as the engine lists them. */
export function selectedIndices(notes: readonly Note[], select: TransformSelect | null): number[] {
  if (!select) return notes.map((_, i) => i);
  if (select.kind === 'indices') return [...select.indices];
  return notes.map((n, i) => (n.step >= Math.min(select.from, select.to) && n.step < Math.max(select.from, select.to) && (!select.ch || n.ch === select.ch) ? i : -1))
    .filter(i => i >= 0);
}

/** One `transformNotes` op against a pattern's notes; mutates `notes` in place. Throws on invalid params. */
export function applyTransform(notes: Note[], verb: TransformVerb, seed: number, select: TransformSelect | null, roots: { id: number; root: number }[], key: number | null, scale: number, lenSteps: number, spb = 16): void {
  const rng = new SplitMix64(seed);
  const chanOk = (id: number) => roots.some(r => r.id === id);
  if ((verb.kind === 'euclidFill' || verb.kind === 'melody') && !chanOk(verb.ch)) throw new Error(`no channel with id ${verb.ch}`);
  if (verb.kind === 'euclidDrums' && verb.voices.some(v => !chanOk(v.ch))) throw new Error('no channel with that id');

  // generators replace every note of their target channel(s) and keep the other
  // channels, so a selection does not scope them (it would leave unselected notes of the
  // target channel under the new ones); it is still validated, like the engine does
  const generative = verb.kind === 'euclidFill' || verb.kind === 'euclidDrums' || verb.kind === 'melody' || verb.kind === 'progression';
  // the notes the verb sees — the engine builds the same index list
  if (select?.kind === 'indices' && select.indices.some(i => !Number.isInteger(i) || i < 0 || i >= notes.length))
    throw new Error('select: a note index is out of range');
  const idx = selectedIndices(notes, generative ? null : select);
  let target: Note[] = idx.map(i => ({ ...notes[i] }));
  if (verb.kind === 'chop' && !(Number.isFinite(verb.len ?? 1) && (verb.len ?? 1) >= MIN_PIECE)) throw new Error('chop len must be at least 0.25 steps (a 64th)');
  if (verb.kind === 'arpeggiate') {
    if (!(ARP_MODES as readonly string[]).includes(verb.mode ?? 'up')) throw new Error(`arpeggiate mode must be one of ${ARP_MODES.join(', ')}`);
    if (!(Number.isFinite(verb.rate ?? 1) && (verb.rate ?? 1) >= MIN_PIECE)) throw new Error('arpeggiate rate must be at least 0.25 steps (a 64th)');
    const gate = verb.gate ?? 0.9;
    if (!(Number.isFinite(gate) && gate >= 0.05 && gate <= 1)) throw new Error('arpeggiate gate must be 0.05..1');
    const oct = verb.octaves ?? 1;
    if (!(Number.isInteger(oct) && oct >= 1 && oct <= 4)) throw new Error('arpeggiate octaves must be 1..4');
  }
  const made = verb.kind === 'chop' ? chopCount(target, verb.len ?? 1) : verb.kind === 'arpeggiate' ? arpCount(target, verb.rate ?? 1) : 0;
  if (made > MAX_MADE) throw new Error(`that would make ${made} notes (at most ${MAX_MADE}): pick fewer notes or a longer step`);

  switch (verb.kind) {
    case 'chord': {
      const harmony = verb.harmony ?? 'diatonic';
      if (!HARMONY_TYPES.includes(harmony)) {
        throw new Error(`chord harmony must be one of ${HARMONY_TYPES.join(', ')} (the other chord types are stamp-only)`);
      }
      if (harmony === 'diatonic' && (key == null || (scale ?? 1) === 0)) {
        throw new Error('chord diatonic needs a project key and scale (`stinstudio key A minor`)');
      }
      const groups = new Map<string, number[]>();
      target.forEach((n, i) => {
        const k = `${n.ch}:${n.step}`;
        const g = groups.get(k);
        if (g) g.push(i); else groups.set(k, [i]);
      });
      // process groups in (channel, step) order: appended tones land deterministically
      const order = [...groups.keys()].sort((a, b) => {
        const [ca, sa] = a.split(':').map(Number);
        const [cb, sb] = b.split(':').map(Number);
        return ca - cb || sa - sb;
      });
      for (const k of order) {
        const g = groups.get(k)!;
        if (g.length !== 1) continue; // a step that already has a chord is not a root
        const i = g[0];
        const n = target[i];
        if (n.muted) continue; // a muted note is not the root of a sounding chord (engine `chord`)
        const root = n.p ?? roots.find(r => r.id === n.ch)?.root;
        if (root == null) continue;
        let ivs: number[];
        if (harmony === 'diatonic') {
          const pc = root % 12;
          const deg = scaleOffsets(scale ?? 1).findIndex(o => ((key ?? 0) + o) % 12 === pc);
          if (deg < 0) continue; // out of scale: leave it alone
          const stack = diatonicStack(scale ?? 1, deg, false);
          ivs = stack.slice(1).map(s => s - stack[0]);
        } else {
          const t = CHORD_TYPES.find(([id]) => id === harmony);
          if (!t) continue;
          ivs = t[1].slice(1);
        }
        const vel = Math.fround(Math.min(1, Math.max(0.05, Math.fround((n.v ?? 1) * 0.9))));
        for (const v of ivs) {
          const p = root + v;
          // a tone already sounding at this step is not doubled — checked against the
          // full pattern (unselected notes, other channels, implicit channel roots)
          // and against tones added earlier in this run
          const sounding = (x: Note) => x.step === n.step && (x.p ?? roots.find(r => r.id === x.ch)?.root) === p;
          if (!target.some(sounding) && !notes.some(sounding)) {
            // the chord's tones on the root's MIDI channel
            target.push({ ch: n.ch, step: n.step, len: n.len ?? 1, p, v: vel, trig: false, ...(n.mch ? { mch: n.mch } : {}) });
          }
        }
      }
      break;
    }
    case 'progression': {
      const ch = verb.ch;
      if (!chanOk(ch)) throw new Error(`no channel with id ${ch}`);
      if (key == null || (scale ?? 1) === 0) throw new Error('progression needs a project key and scale (`stinstudio key A minor`)');
      const n = scaleOffsets(scale ?? 1).length;
      const degrees = verb.degrees ?? [];
      if (degrees.length) {
        if (degrees.length > 32) throw new Error('progression degrees: at most 32 entries');
        const bad = degrees.find(d => !Number.isInteger(d) || d < 0 || d >= n);
        if (bad != null) throw new Error(`progression degrees must be 0..${n - 1} in this scale (got ${bad})`);
      } else {
        const bars = verb.bars ?? 4;
        if (bars < 1 || bars > 32) throw new Error('progression bars must be 1..=32');
        const template = verb.template ?? 'pop';
        if (template !== 'chance' && !PROGRESSION_TEMPLATES.some(([id]) => id === template)) {
          throw new Error(`unknown progression template \`${template}\` (${PROGRESSION_TEMPLATES.map(([id]) => id).join(', ')}, chance)`);
        }
      }
      const degs = degrees.length
        ? degrees
        : progressionDegrees(verb.template ?? 'pop', Math.max(1, verb.bars ?? 4), seed, n) ?? [];
      // the generator owns its channel: like euclidFill, its previous notes make way
      for (let i = target.length - 1; i >= 0; i--) if (target[i].ch === ch) target.splice(i, 1);
      const chords = degs.map(d => {
        const stack = diatonicStack(scale ?? 1, d, true);
        const base = 48 + (((key ?? 0) + stack[0]) % 12);
        return stack.map(s => base + (s - stack[0]));
      });
      if (verb.voiceLead ?? true) {
        for (let i = 1; i < chords.length; i++) {
          const prev = [...chords[i - 1]].sort((a, b) => a - b);
          let best: { cost: number; cand: number[] } | null = null;
          for (let r = 0; r < chords[i].length; r++) {
            const cand = [...chords[i]];
            for (let k = 0; k < r; k++) cand[k] += 12;
            const sorted = [...cand].sort((a, b) => a - b);
            let cost = 0;
            sorted.forEach((v, j) => { cost += Math.abs(v - prev[Math.min(j, prev.length - 1)]); });
            if (!best || cost < best.cost) best = { cost, cand };
          }
          if (best) chords[i] = best.cand;
        }
      }
      chords.forEach((chd, bar) => {
        [...chd].sort((a, b) => a - b).forEach(p => target.push({ ch, step: bar * spb, len: spb, p, v: 0.75, trig: false }));
      });
      break;
    }
    case 'humanize': {
      const maxJitter = Math.fround(0.34 * clamp01(verb.timing ?? 0.5));
      const vel = clamp01(verb.velocity ?? 0.5);
      for (const n of target) {
        n.step = Math.max(0, Math.fround(n.step + Math.fround(rng.pm1() * maxJitter)));
        const nudge = Math.fround(1 + Math.fround(Math.fround(rng.pm1() * 0.5) * vel));
        n.v = Math.min(1, Math.max(0, Math.fround(Math.fround((n.v ?? 1) * nudge))));
      }
      break;
    }
    case 'quantize': {
      const grid = Math.fround(Math.max(0.25, verb.grid ?? 1));
      const amount = Math.fround(clamp01(verb.amount ?? 1));
      const ks = verb.scaleAware && key != null ? { key, mask: scaleMask(scale ?? 1) } : null;
      for (const n of target) {
        const tgt = Math.fround(Math.round(Math.fround(n.step / grid)) * grid);
        n.step = Math.fround(n.step + Math.fround((tgt - n.step) * amount));
        n.v = n.v ?? 1;
        if (ks) {
          const root = roots.find(r => r.id === n.ch)?.root ?? 60;
          n.p = snapMidi(n.p ?? root, ks.key, ks.mask);
        }
      }
      break;
    }
    case 'euclidFill': {
      for (let i = target.length - 1; i >= 0; i--) if (target[i].ch === verb.ch) target.splice(i, 1);
      const onsets = euclideanOnsets(verb.k, verb.n, verb.rotate ?? 0);
      const slot = Math.fround(lenSteps / Math.max(1, verb.n));
      let hits = 0;
      onsets.forEach((on, i) => {
        if (on) {
          // every fourth emitted onset accents to full; like the engine's serde, `v` is
          // written only when it is not exactly 1 (so vel 1 = no `v` at all)
          const vel = verb.vel ?? 0.7;
          target.push({ ch: verb.ch, step: Math.fround(i * slot), len: Math.fround(Math.min(1, Math.max(0.25, slot))), trig: true, ...(hits++ % 4 === 0 || vel === 1 ? {} : { v: vel }) });
        }
      });
      break;
    }
    case 'strum': {
      // group by (channel, step) wherever the notes sit in the array
      const groups = new Map<string, number[]>();
      target.forEach((n, i) => {
        const k = `${n.ch}:${n.step}`;
        const g = groups.get(k);
        if (g) g.push(i); else groups.set(k, [i]);
      });
      const width = Math.fround(verb.width ?? 0.5);
      const ramp = Math.fround(verb.ramp ?? 0);
      for (const g of groups.values()) {
        if (g.length < 2) continue;
        g.sort((a, b) => (target[a].p ?? 60) - (target[b].p ?? 60));
        g.forEach((i, k) => {
          const n = target[i];
          const end = Math.fround(n.step + n.len);
          n.step = Math.fround(n.step + Math.fround(k * width));
          // FL's "Preserve end" (the default): the delayed note ends where it ended; a step trigger has no end
          if (verb.keepEnds !== false && n.trig !== true) n.len = Math.max(Math.fround(end - n.step), Math.min(0.25, n.len));
          n.v = Math.min(1, Math.max(0, Math.fround((n.v ?? 1) + Math.fround(k * ramp))));
          if (n.v === 1) delete n.v; // the engine omits full velocity when serializing notes
        });
      }
      break;
    }
    case 'euclidDrums': {
      const bars = Math.max(1, verb.bars ?? 2);
      // the seed shades each voice's velocity ±15 % (its own stream, like the engine)
      const shade = new SplitMix64(seed);
      for (const v of verb.voices) {
        for (let i = target.length - 1; i >= 0; i--) if (target[i].ch === v.ch) target.splice(i, 1);
        const vel = Math.min(1, Math.max(0.1, Math.fround(Math.fround(v.vel ?? 0.7) * Math.fround(1 + Math.fround(shade.pm1() * Math.fround(0.15))))));
        const onsets = euclideanOnsets(v.k, v.n, v.rotate ?? 0);
        const slot = Math.fround((bars * spb) / Math.max(1, v.n));
        let hits = 0;
        onsets.forEach((on, i) => {
          if (on) {
            target.push({ ch: v.ch, step: Math.fround(i * slot), len: Math.fround(Math.min(1, Math.max(0.25, slot))), trig: true, p: undefined, v: hits++ % 4 === 0 ? 1 : vel });
          }
        });
      }
      break;
    }
    case 'melody': {
      // a melody replaces its channel, like euclidFill: a second run does not stack
      for (let i = target.length - 1; i >= 0; i--) if (target[i].ch === verb.ch) target.splice(i, 1);
      const bars = Math.max(1, verb.bars ?? 2);
      const rep = Math.max(1, verb.repeat ?? 1);
      const density = Math.min(1, Math.max(0.05, verb.density ?? 0.5));
      const mask = scaleMask(scale ?? 1);
      const degrees = Array.from({ length: 12 }, (_, pc) => pc).filter(pc => mask & (1 << pc));
      const n = degrees.length;
      let deg = 0;
      const seq: { d: number; len: number }[] = [];
      for (let bar = 0; bar < bars; bar++) {
        // the first `repeat` bars invent the motif; later bars replay their cycle's
        // rhythm with the walk nudged ±1 degree
        const build = bar < rep;
        for (let slot = 0; slot < spb; slot++) {
          let d: number; let len: number;
          if (build) {
            len = rng.unit() < Math.fround(0.3) ? 2 : 1;
            if (rng.unit() < density) {
              deg = Math.min(n - 1, Math.max(0, deg + [0, -1, 1, 2, -2][rng.below(5)]));
              seq.push({ d: deg, len });
              d = deg;
            } else {
              seq.push({ d: -1, len });
              d = -1;
            }
          } else {
            const src = seq[(bar % rep) * spb + slot];
            if (src.d < 0) { d = -1; len = src.len; }
            else { deg = Math.min(n - 1, Math.max(0, deg + [0, -1, 1][rng.below(3)])); d = deg; len = src.len; }
          }
          if (d < 0) continue;
          const midi = 48 + (key ?? 0) + degrees[d % n];
          target.push({ ch: verb.ch, step: bar * spb + slot, len, p: midi, v: 0.8, trig: false });
        }
      }
      break;
    }
    case 'lfo': {
      // FL's LFO tool: each note reads the oscillator at its own position, so the shape is
      // baked into the lane property as if drawn by hand. The engine (`transform.rs` `lfo`)
      // runs the same formulas — Math.fround only where the engine rounds to f32.
      const rate = Number.isFinite(verb.rate) && verb.rate! > 0 ? Math.max(0.25, verb.rate!) : 1;
      const depth = clamp01(verb.depth ?? 0.5);
      const center = clamp01(verb.center ?? 0.5);
      const phase = Number.isFinite(verb.phase) ? Math.min(1, Math.max(0, verb.phase ?? 0)) : 0;
      const fade = Number.isFinite(verb.fade) ? Math.max(0, verb.fade ?? 0) : 0;
      const lane = verb.lane ?? 'velocity';
      const seedBig = BigInt(Math.max(0, Math.floor(seed)));
      for (const n of target) {
        const beats = n.step / 4;
        const u = beats / rate + phase;
        const k = Math.max(0, Math.floor(u));
        const f = u - k;
        const rand01 = new SplitMix64(Number(seedBig ^ BigInt(k))).unit();
        const s = lfoShapeAt(verb.shape ?? 'sine', f, rand01);
        const amp = fade > 0 ? Math.fround(Math.min(1, beats / fade)) : 1;
        const d = (s - 0.5) * depth * amp;
        if (lane === 'pan') n.pan = Math.fround(Math.min(1, Math.max(-1, (center - 0.5) * 2 + 2 * d)));
        else if (lane === 'fine') n.fine = Math.fround(Math.min(1200, Math.max(-1200, (center - 0.5) * 2400 + 2400 * d)));
        else n.v = clamp01(Math.fround(center + d));
        // the engine's serde omits a note's v == 1 / pan == 0 / fine == 0 — the mock must too,
        // so fixture parity and round-trips stay equal
        if (lane === 'pan' && n.pan === 0) delete n.pan;
        else if (lane === 'fine' && n.fine === 0) delete n.fine;
        else if (lane === 'velocity' && n.v === 1) delete n.v;
      }
      break;
    }
  }

  if (verb.kind === 'chop') target = chopNotes(target, verb.len ?? 1);
  else if (verb.kind === 'glue') target = glueNotes(target, roots);
  else if (verb.kind === 'arpeggiate') target = arpeggiateNotes(target, roots, verb.mode ?? 'up', verb.rate ?? 1, verb.gate ?? 0.9, verb.octaves ?? 1, rng);

  if (!select || generative) {
    notes.splice(0, notes.length, ...target);
  } else if (verb.kind === 'chord' || verb.kind === 'chop' || verb.kind === 'glue' || verb.kind === 'arpeggiate') {
    // chord grew its selection (roots stay, tones appended): everything unselected
    // stays, the roots keep their slots and the appended tones follow the target
    const selected = new Set(idx);
    const merged = notes.filter((_, i) => !selected.has(i));
    merged.push(...target);
    notes.splice(0, notes.length, ...merged);
  } else {
    idx.forEach((ni, k) => { notes[ni] = target[k]; });
  }
}
