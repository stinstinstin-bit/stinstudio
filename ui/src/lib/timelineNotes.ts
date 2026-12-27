// Notes and hits placed straight on the timeline: a track that plays one sound (`Track.instrument`)
// is edited note by note, without making or choosing a pattern first. The clips under the notes are
// made, grown, unrolled and removed as the notes need it. Pure: what to show and the ops to send;
// views/Playlist.tsx holds the pointer.
import type { Channel, Clip, Id, Note, Op, Pattern, Project } from '../api/types';
import { newClip, TOTAL } from './clipOps';
import { FAMILY } from './color';
import { factoryFile } from './factory';
import { isClipPattern, trackInstrument, wholeBars } from './instrumentTracks';
import { keyOf } from './pattern';
import { isSlideBass, slides } from './slideBass';

const EPS = 1e-6;

/** One sounding note of the track, where it plays: in clip `clip`, its pattern's note `i`, repeat `pass`. */
export interface LaneNote { clip: Id; i: number; pass: number; beat: number; len: number; key: number; note: Note }
export const laneKey = (n: { clip: Id; i: number; pass: number }) => `${n.clip}:${n.i}:${n.pass}`;

/** The lane's rows: `hits`, one row for a sound played at one pitch (a drum); else the keys `lo`..`hi`. */
export interface LaneRows { hits: boolean; lo: number; hi: number }

/** Names of samples that are played as notes, not hits, though they are one-shots. */
const TONAL = /808|bass|sub|key|piano|lead|pad|pluck|bell|chord|synth|string|vox|vocal|guitar|flute|horn|brass/i;
const DRUM = /kick|snare|clap|hat|perc|rim|tom|cymbal|crash|ride|shaker|snap/i;

/** Whether channel `ch` is a drum: a sample hit at its own pitch. */
export function isHitChannel(p: Project, ch: Channel): boolean {
  if (ch.kind !== 'sample') return false;
  const src = p.sources.find(s => s.id === ch.source), f = src && factoryFile(src.path);
  // a sound that slides needs its keys, whatever it is called
  if (f?.pitched || slides(ch) || isSlideBass(ch, src)) return false;
  const name = `${ch.name} ${src?.name ?? ''}`;
  return DRUM.test(name) || !TONAL.test(name);
}

const patClips = (p: Project, ti: number) => p.clips.filter(c => c.track === ti && c.kind === 'pat');

/** Every note of track `ti`'s own sound as it plays (repeats included, muted ones left out). */
export function laneNotes(p: Project, ti: number): LaneNote[] {
  const chId = trackInstrument(p, ti), chan = p.channels?.find(c => c.id === chId), out: LaneNote[] = [];
  if (!chan) return out;
  for (const c of patClips(p, ti)) {
    const pt = p.patterns.find(x => x.id === c.ref); if (!pt) continue;
    eachPass(pt, c, (n, i, pass, at) => {
      if (n.ch === chId && !n.muted) out.push({ clip: c.id, i, pass, beat: c.start + at, len: Math.min(n.len / 4, c.len - at), key: keyOf(n, chan), note: n });
    });
  }
  return out;
}

/** Calls `f` for each note clip `c` plays of `pt`, with the repeat and its beat in the clip. */
function eachPass(pt: Pattern, c: Clip, f: (n: Note, i: number, pass: number, at: number) => void) {
  if (!(pt.len > 0)) return;
  for (let k = Math.floor(c.offset / pt.len); k * pt.len - c.offset < c.len - EPS; k++) {
    pt.notes.forEach((n, i) => {
      if (n.step / 4 >= pt.len - EPS) return;
      const at = k * pt.len - c.offset + n.step / 4;
      if (at >= -EPS && at < c.len - EPS) f(n, i, k, Math.max(0, at));
    });
  }
}

/** The rows track `ti` shows its notes on: the same for all its clips, at least an octave for a melody. */
export function laneRows(p: Project, ti: number): LaneRows {
  const chan = p.channels?.find(c => c.id === trackInstrument(p, ti));
  let lo = 127, hi = 0;
  const seen = new Set<Id>();
  for (const c of patClips(p, ti)) {
    if (seen.has(c.ref)) continue;
    seen.add(c.ref);
    for (const n of p.patterns.find(x => x.id === c.ref)?.notes ?? []) {
      if (n.ch !== chan?.id || n.muted) continue;
      const k = keyOf(n, chan); lo = Math.min(lo, k); hi = Math.max(hi, k);
    }
  }
  const empty = lo > hi, root = chan?.root ?? 60;
  if (chan && isHitChannel(p, chan) && (empty || lo === hi)) return { hits: true, lo: empty ? root : lo, hi: empty ? root : lo };
  if (empty) { lo = root; hi = root; }
  // a step of room above and below, whole octave at least
  lo = Math.max(0, lo - 2); hi = Math.min(127, hi + 2);
  while (hi - lo < 12) { if (hi < 127) hi++; if (hi - lo < 12 && lo > 0) lo--; }
  return { hits: false, lo, hi };
}

/** The key of a click `y` px into a lane body `h` px high; null on a drum's lane (its own key). */
export const keyAtY = (r: LaneRows, y: number, h: number): number | null =>
  r.hits ? null : Math.max(r.lo, Math.min(r.hi, r.hi - Math.floor(y / (h / (r.hi - r.lo + 1)))));

/** Where key `key` is drawn in a lane body `h` px high: top and height. */
export function rowBox(r: LaneRows, key: number, h: number): { y: number; h: number } {
  if (r.hits) return { y: Math.min(4, h * 0.12), h: Math.max(2, h - 2 * Math.min(4, h * 0.12)) };
  const rh = h / (r.hi - r.lo + 1);
  return { y: (r.hi - key) * rh, h: Math.max(2, rh - (rh > 4 ? 1 : 0)) };
}

/** A note to put: `beat` and `len` in song beats; what else it carries comes with `note`. */
export interface NewNote { beat: number; len: number; note: Omit<Note, 'step' | 'len'> }
export interface LaneEdit { remove?: readonly { clip: Id; i: number; pass: number }[]; add?: readonly NewNote[] }

interface Work { clip: Clip; pattern: Pattern; own: boolean; notes: { n: Note; id: string | null }[]; emptied: boolean }

/**
 * One gesture on track `ti` of `p` (the song when it began). Every `ops(edit)` gives the ops that take
 * the song from the last edit shown to this one, so that dragging back and forth leaves nothing behind.
 * `barAt`: the bar around a beat (start, length). `alloc` gives new ids.
 */
export class LaneGesture {
  private ids = new Map<string, Id>();
  private shown = new Map<Id, { clip: Clip; pattern: Pattern }>();
  private dropped = new Set<Id>();
  private marked = new Set<Id>();
  constructor(private p: Project, private ti: number, private barAt: (beat: number) => { start: number; len: number }, private alloc: () => Id) {}

  private id(key: string): Id {
    let v = this.ids.get(key);
    if (v == null) { v = this.alloc(); this.ids.set(key, v); }
    return v;
  }

  /** Clip `c` ready for note edits: its notes in its own beats, repeats written out where it has them. */
  private open(c: Clip): Work | null {
    const p = this.p, pt = p.patterns.find(x => x.id === c.ref); if (!pt) return null;
    const own = isClipPattern(p, pt.id), users = p.clips.reduce((n, x) => n + (x.kind === 'pat' && x.ref === pt.id ? 1 : 0), 0);
    const flat = c.offset < EPS && c.len <= pt.len + EPS && !pt.channelLoops;
    // in place: the clip's own notes (a linked copy follows on purpose), or a pattern only it plays
    if (flat && (own || users === 1)) return { clip: { ...c }, pattern: pt, own, notes: pt.notes.map((n, i) => ({ n, id: laneKey({ clip: c.id, i, pass: 0 }) })), emptied: false };
    const notes: Work['notes'] = [];
    eachPass(pt, c, (n, i, pass, at) => notes.push({ n: { ...n, step: at * 4 }, id: laneKey({ clip: c.id, i, pass }) }));
    const { channelLoops: _l, channelLoopModes: _m, ...rest } = pt as Pattern & { channelLoopModes?: unknown };
    return { clip: { ...c, offset: 0, ref: this.id('p' + c.id) }, pattern: { ...rest, id: this.id('p' + c.id) }, own: true, notes, emptied: false };
  }

  /** The room from `beat` on until the next clip of the track (any kind), in beats. */
  private roomTo(beat: number, work: Map<Id, Work>, not?: Id): number {
    let end = TOTAL;
    for (const c of this.p.clips) if (c.track === this.ti && c.id !== not && !work.has(c.id) && c.start >= beat - EPS) end = Math.min(end, c.start);
    for (const w of work.values()) if (w.clip.id !== not && w.clip.start >= beat - EPS) end = Math.min(end, w.clip.start);
    return end;
  }

  /**
   * On a track whose overlapping notes slide: the part that starts where `w` ends becomes one with it,
   * so that a note can reach into its first note (two parts never slide into each other). False when
   * no such part follows, or one that plays differently.
   */
  private join(w: Work, work: Map<Id, Work>): boolean {
    const end = w.clip.start + w.clip.len, next = (c: Clip) => c.id !== w.clip.id && Math.abs(c.start - end) < EPS;
    const c = this.p.clips.find(c => c.track === this.ti && c.kind === 'pat' && !work.has(c.id) && next(c) && isClipPattern(this.p, c.ref));
    const o = [...work.values()].find(x => x.own && next(x.clip)) ?? (c && this.open(c));
    if (!o || o.clip.muted !== w.clip.muted || o.clip.gain !== w.clip.gain || o.clip.pan !== w.clip.pan) return false;
    for (const x of o.notes) w.notes.push({ n: { ...x.n, step: x.n.step + (o.clip.start - w.clip.start) * 4 }, id: null });
    w.clip.len += o.clip.len;
    work.set(o.clip.id, { ...o, clip: { ...o.clip, start: -1, len: 0 }, notes: [], emptied: true });
    return true;
  }

  private clipFor(beat: number, work: Map<Id, Work>): Work | null {
    const covers = (c: Clip) => c.start <= beat + EPS && beat < c.start + c.len - EPS;
    for (const w of work.values()) if (covers(w.clip)) return w;
    const mine = patClips(this.p, this.ti);
    for (let i = mine.length - 1; i >= 0; i--) if (!work.has(mine[i].id) && covers(mine[i])) {
      const w = this.open(mine[i]); if (w) work.set(mine[i].id, w);
      return w;
    }
    // audio lies here: no notes on top of it
    if (this.p.clips.some(c => c.track === this.ti && c.kind !== 'pat' && covers(c))) return null;
    const bar = this.barAt(beat);
    // the clip that ends where this bar starts grows: a beat stays one part, not a part per bar
    const ends = (c: Clip) => Math.abs(c.start + c.len - bar.start) < EPS;
    let prev = [...work.values()].find(w => ends(w.clip) && w.own);
    if (!prev) {
      const c = mine.find(c => !work.has(c.id) && ends(c) && isClipPattern(this.p, c.ref));
      if (c) { prev = this.open(c) ?? undefined; if (prev) work.set(c.id, prev); }
    }
    if (prev) { prev.clip.len = Math.min(bar.start + bar.len, this.roomTo(bar.start, work, prev.clip.id)) - prev.clip.start; return covers(prev.clip) ? prev : null; }
    // a new part: the bar, less what lies in it already
    let start = bar.start;
    for (const c of [...this.p.clips.filter(c => !work.has(c.id)), ...[...work.values()].map(w => w.clip)]) {
      if (c.track === this.ti && c.start + c.len <= beat + EPS) start = Math.max(start, c.start + c.len);
    }
    const t = this.p.tracks[this.ti], key = 'n' + bar.start, id = this.id('c' + key), pat = this.id('p' + key);
    const len = Math.min(bar.start + bar.len, this.roomTo(beat, work)) - start;
    const w: Work = {
      clip: newClip(id, this.ti, start, len, 'pat', pat), own: true, notes: [], emptied: false,
      pattern: { id: pat, name: t?.name ?? 'Clip', color: t?.color ?? FAMILY.fx, len: wholeBars(len, bar.len), minLen: wholeBars(len, bar.len), bar: bar.len, notes: [] },
    };
    work.set(id, w);
    return w;
  }

  ops(edit: LaneEdit): Op[] {
    const work = new Map<Id, Work>(), chan = this.p.channels?.find(c => c.id === trackInstrument(this.p, this.ti));
    for (const r of edit.remove ?? []) {
      let w = work.get(r.clip);
      if (!w) {
        const c = this.p.clips.find(x => x.id === r.clip); w = (c && this.open(c)) ?? undefined;
        if (!w) continue;
        work.set(r.clip, w);
      }
      const id = laneKey(r);
      w.notes = w.notes.filter(x => x.id !== id);
      w.emptied = true;
    }
    for (const a of [...(edit.add ?? [])].sort((x, y) => x.beat - y.beat)) {
      if (a.beat < -EPS || a.beat >= TOTAL - EPS) continue;
      const w = this.clipFor(a.beat, work); if (!w) continue;
      const c = w.clip, at = a.beat - c.start;
      // a note reaching past its part: the part grows by whole bars while there is room
      while (w.own && a.beat + a.len > c.start + c.len + EPS) {
        const end = c.start + c.len, to = Math.min(end + this.barAt(end).len, this.roomTo(end, work, c.id));
        if (to <= end + EPS) { if (slides(chan) && this.join(w, work)) continue; break; }
        c.len = to - c.start;
      }
      const n = { ...a.note, step: at * 4, len: Math.max(0.05, Math.min(a.len, c.len - at) * 4) } as Note;
      const k = chan ? keyOf(n, chan) : 0;
      // the same sound twice at one moment is one note: the new one
      w.notes = w.notes.filter(x => !(x.n.ch === n.ch && Math.abs(x.n.step - n.step) < 0.01 && chan && keyOf(x.n, chan) === k));
      w.notes.push({ n, id: null });
    }
    // what the song should show now, against what the last edit left in it
    const next = new Map<Id, { clip: Clip; pattern: Pattern }>(), gone = new Set<Id>();
    for (const w of work.values()) {
      if (w.own && w.emptied && !w.notes.length) { gone.add(w.clip.id); continue; }
      const bar = w.pattern.bar ?? 4, l = Math.max(wholeBars(w.clip.len, bar), w.own ? 0 : w.pattern.len);
      next.set(w.clip.id, { clip: w.clip, pattern: { ...w.pattern, len: l, minLen: l, notes: w.notes.map(x => x.n).sort((x, y) => x.step - y.step) } });
    }
    const orig = (id: Id) => this.p.clips.find(c => c.id === id);
    const puts: Clip[] = [], pats: Pattern[] = [], removes: Id[] = [];
    for (const s of next.values()) { puts.push(s.clip); pats.push(s.pattern); }
    for (const [id, s] of this.shown) {
      if (next.has(id) || gone.has(id)) continue;
      const o = orig(id);
      if (!o) { removes.push(id); continue; }
      puts.push(o);
      const back = this.p.patterns.find(x => x.id === s.pattern.id); if (back) pats.push(back);
    }
    for (const id of this.dropped) if (!gone.has(id) && !next.has(id)) {
      const o = orig(id), back = o && this.p.patterns.find(x => x.id === o.ref);
      if (o) puts.push(o);
      if (back) pats.push(back);
    }
    for (const id of gone) if (orig(id) || this.shown.has(id)) removes.push(id);
    this.shown = next; this.dropped = gone;
    for (const s of next.values()) if (!isClipPattern(this.p, s.pattern.id) && !this.p.patterns.some(x => x.id === s.pattern.id)) this.marked.add(s.pattern.id);
    const live = [...this.marked];
    return [
      ...pats.map(pattern => ({ op: 'putPattern', pattern }) as Op),
      ...(live.length ? [{ op: 'markClipPatterns', ids: live } as Op] : []),
      ...(puts.length ? [{ op: 'putClips', clips: puts } as Op] : []),
      ...(removes.length ? [{ op: 'removeClips', ids: removes } as Op] : []),
    ];
  }
}
