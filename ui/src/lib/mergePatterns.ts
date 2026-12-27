// FL Studio's "Merge selected clips" for pattern clips (Playlist › Edit, Ctrl+G): the selected pattern
// clips, on any tracks and at any times, become ONE clip of a new pattern that plays exactly what they
// played. The new clip sits at the earliest start on the topmost track of the selection; the original
// clips go, the original patterns stay (FL: "the original Patterns still exist").
//
// Timing follows the engine's playback (rt.rs, graph.rs): a clip plays its pattern from `offset`,
// repeating every `pattern.len` beats while the clip lasts, and a note sounds only when it starts
// inside the clip, cut at the clip's end. Channel loops are expanded into the notes they play, notes
// at or past the pattern's end are left out (they are silent), and swing that the new pattern cannot
// reproduce at the note's new place is written into its position.
import type { Channel, Clip, Id, Note, Op, Pattern, Project } from '../api/types';
import { TOTAL_BEATS } from '../api/types';
import { barOf, laneRateOf, loops16Of, DEFAULT_LANE_RATE, MAX_LOOP_NOTES, swingOffset } from './pattern';
import { placer } from './feel';

export interface MergePlan {
  ops: Op[];
  pattern: Pattern;
  clip: Clip;
  /** The pattern clips that were merged (removed). */
  merged: Id[];
}

/** `tracksDiffer`: the clips sit on tracks that would sound them differently (mixer insert of a channel
 *  that follows its track, track volume or mute), so moving them onto one track would change the mix. */
export type MergeRefusal = 'fewClips' | 'empty' | 'tooMany' | 'tracksDiffer';

const r6 = (x: number) => Math.round(x * 1e6) / 1e6;

function freshName(existing: ReadonlySet<string>, base: string): string {
  if (!existing.has(base)) return base;
  for (let k = 2; ; k++) if (!existing.has(`${base} ${k}`)) return `${base} ${k}`;
}

/** The notes one pass of `pt` plays (its channel loops expanded), in pattern steps, before swing. */
function passNotes(pt: Pattern, chans: ReadonlyMap<Id, Channel>): Note[] {
  const end = pt.len * 4;
  const loops = loops16Of(pt);
  const out: Note[] = [];
  for (const n of pt.notes) {
    if (!chans.has(n.ch) || n.step >= end - 1e-4) continue;
    const loop = loops[String(n.ch)];
    if (!loop) { out.push(n); continue; }
    // the loop's cell repeats to fill the pattern; anything the cell holds past the loop is silent
    if (n.step >= loop - 1e-4) continue;
    for (let s = n.step; s < end - 1e-4; s += loop) out.push({ ...n, step: s });
  }
  return out;
}

/**
 * Plans merging the pattern clips among `ids` (other clip kinds are ignored). Returns the ops for ONE
 * undo step, or why nothing can be merged: fewer than two pattern clips, nothing audible or muted to
 * carry over, or more notes than one pattern may hold.
 */
export function planMergePatternClips(
  project: Project,
  ids: readonly Id[],
  name: (first: Pattern) => string,
  allocId: () => Id,
): MergePlan | MergeRefusal {
  const want = new Set(ids);
  const pats = new Map(project.patterns.map(p => [p.id, p]));
  const clips = project.clips
    .filter(c => want.has(c.id) && c.kind === 'pat' && pats.has(c.ref) && c.len > 0)
    .sort((a, b) => a.track - b.track || a.start - b.start || a.id - b.id);
  if (clips.length < 2) return 'fewClips';

  const chans = new Map((project.channels ?? []).map(c => [c.id, c]));
  const start = Math.min(...clips.map(c => c.start));
  const end = Math.max(...clips.map(c => c.start + c.len));
  const track = Math.min(...clips.map(c => c.track));
  // the earliest clip on the topmost track leads: its pattern names, colours and sets the grid of the result
  const lead = clips.filter(c => c.track === track).sort((a, b) => a.start - b.start)[0];
  const first = pats.get(lead.ref)!;
  const bar = barOf(first);

  // every note ends on the lead's track: refuse where another track would have sounded it differently
  const tracks = project.tracks;
  const leadTr = tracks[track];
  for (const c of clips) {
    const tr = tracks[c.track];
    if (!tr || !leadTr || tr === leadTr) continue;
    if (Math.abs(tr.vol - leadTr.vol) > 1e-6 || !!tr.muted !== !!leadTr.muted) return 'tracksDiffer';
    // a channel without its own insert plays through its clip's track insert
    if (tr.insert !== leadTr.insert && pats.get(c.ref)!.notes.some(n => (chans.get(n.ch)?.insert ?? null) == null)) return 'tracksDiffer';
  }

  const usedPats = [...new Set(clips.map(c => c.ref))].map(id => pats.get(id)!);
  // one swing for the result when every source agrees; otherwise none, and the swing goes into the notes
  const swings = new Set(usedPats.map(p => p.swing ?? 0));
  const swing = swings.size === 1 ? [...swings][0] : 0;
  const chSwing = (ch: Id) => chans.get(ch)?.func?.swing ?? 0;

  // a channel keeps its lane step size where every source pattern that plays it agrees
  const rates: Record<string, number> = {};
  const rateConflict = new Set<string>();
  for (const pt of usedPats) {
    for (const ch of new Set(pt.notes.map(n => n.ch))) {
      const k = String(ch), r = laneRateOf(pt, ch);
      if (rateConflict.has(k)) continue;
      if (k in rates && rates[k] !== r) { rateConflict.add(k); delete rates[k]; } else rates[k] = r;
    }
  }
  for (const k of Object.keys(rates)) if (rates[k] === DEFAULT_LANE_RATE) delete rates[k];

  const allMuted = clips.every(c => c.muted);
  const notes: Note[] = [];
  const seen = new Map<string, number>();
  let tooMany = false;
  for (const c of clips) {
    const pt = pats.get(c.ref)!;
    if (pt.len <= 0) continue;
    const pass = passNotes(pt, chans);
    if (!pass.length) continue;
    const place = pt.stinFeel ? placer(project, pt) : null;
    const base = c.start - c.offset, cEnd = c.start + c.len;
    const r0 = Math.floor((c.start - base) / pt.len) - 1, r1 = Math.floor((cEnd - base) / pt.len);
    for (let r = r0; r <= r1 && !tooMany; r++) {
      for (const n of pass) {
        const at = base + r * pt.len + n.step / 4; // the note's unswung beat on the timeline
        if (at < c.start - 1e-9 || at >= cEnd - 1e-9) continue;
        const was = swingOffset(n.step, Math.min(1, (pt.swing ?? 0) + chSwing(n.ch)));
        let step = r6((at - start) * 4);
        const now = swingOffset(step, Math.min(1, swing + chSwing(n.ch)));
        // where the new pattern would swing it differently, move it so it still plays where it did: at
        // `step + was`, which the new pattern reaches as `step' + now` (off the grid `now` is 0)
        if (Math.abs(was - now) > 1e-9) step = r6(step + was - now);
        let len = Math.min(n.len, (cEnd - at) * 4), v = n.v;
        if (place) {
          // a groove counts from its own pattern's start and quantize belongs to it: what they do goes
          // into the merged notes, kept just off an odd step the merged pattern would swing
          const key = n.p ?? chans.get(n.ch)?.root ?? 60, to = place(n.ch, key, chSwing(n.ch), { step: n.step, len: n.len, vel: n.v ?? 1 });
          step = Math.max(0, r6((at - start) * 4 + to.step - n.step));
          if (swingOffset(step, Math.min(1, swing + chSwing(n.ch))) > 0) step = r6(Math.round(step) + 2e-3);
          len = Math.min(to.len, (cEnd - start) * 4 - step); v = to.vel === 1 ? undefined : to.vel;
        }
        len = r6(len);
        if (len <= 0) continue;
        const nn: Note = { ...n, step, len };
        if (place) { if (v == null) delete nn.v; else nn.v = v; }
        // a muted clip's notes come along silent, unless the whole merge is of muted clips
        if (c.muted && !allMuted) nn.muted = true;
        // the same note of one pattern twice (overlapping clips of that pattern) is kept once, at the longer
        // length; the same pitch from two different patterns is a deliberate layer and stays
        const key = `${c.ref}|${nn.ch}|${nn.step}|${nn.p ?? ''}`;
        const dup = seen.get(key);
        if (dup != null) {
          const d = notes[dup];
          if (nn.len > d.len) notes[dup] = { ...nn, muted: d.muted && nn.muted ? true : undefined };
          else if (d.muted && !nn.muted) notes[dup] = { ...d, muted: undefined };
          continue;
        }
        seen.set(key, notes.length);
        notes.push(nn);
        if (notes.length > MAX_LOOP_NOTES) { tooMany = true; break; }
      }
    }
  }
  if (tooMany) return 'tooMany';
  for (const n of notes) if (!n.muted) delete n.muted;
  if (!notes.length) return 'empty';
  notes.sort((a, b) => a.step - b.step || a.ch - b.ch || (a.p ?? 0) - (b.p ?? 0));

  const span = Math.min(TOTAL_BEATS, end - start);
  const pattern: Pattern = {
    id: allocId(),
    name: freshName(new Set(project.patterns.map(p => p.name)), name(first)),
    color: first.color,
    len: Math.ceil(span / bar - 1e-6) * bar,
    minLen: Math.ceil(span / bar - 1e-6) * bar,
    bar,
    notes,
    ...(swing > 0 ? { swing } : {}),
    ...(Object.keys(rates).length ? { channelRates: rates } : {}),
  };
  const clip: Clip = {
    ...lead,
    id: allocId(),
    track,
    start,
    len: span,
    offset: 0,
    ref: pattern.id,
    muted: allMuted,
  };
  const merged = clips.map(c => c.id);
  return {
    ops: [
      { op: 'putPattern', pattern },
      { op: 'removeClips', ids: merged },
      { op: 'putClips', clips: [clip] },
    ],
    pattern,
    clip,
    merged,
  };
}
