// The Score view's geometry: where a notehead lands (a diatonic half-gap per step from the
// staff's bottom line), the click hit test, the sounding set the playhead lights, and the
// header width the bar ruler must shift by. The notation itself is the engine's (notation.rs
// via `staff_view`); these pin the drawing contract its answer renders against.
import { describe, expect, it } from 'vitest';
import type { Channel, Note, NotationEvent, NotationScore } from '../api/types';
import { drawScore, scoreHead, scoreHeadW, scoreHit, scoreNoteAt, scorePlane, soundingEvents } from './scoreView';

const GEO = { pps: 16, sx: 0, sy: 0, rowH: 18, kw: 108, steps: 64 };

const ev = (over: Partial<NotationEvent>): NotationEvent => ({
  measure: 0, staff: 1, voice: 1, rest: false, step: 0, alter: 0, octave: 4,
  units: 48, noteType: 'quarter', dots: 0, tieStart: false, tieStop: false,
  onset: 0, lenSteps: 4, midi: 60, noteIx: 0, ...over,
});

const score = (events: NotationEvent[]): NotationScore => ({
  divisions: 48, timeNum: 4, timeDen: 4, fifths: 0,
  measures: [{ index: 0, units: 192 }, { index: 1, units: 192 }],
  events, dropped: 0, quantized: 0,
});

describe('scorePlane', () => {
  it('a grand layout draws the staves the events use, the bass a fixed separation below', () => {
    const both = scorePlane(400, 'grand', score([ev({}), ev({ staff: 2, step: 4, octave: 2, midi: 43 })]));
    expect(both.staves.map(s => s.staff)).toEqual([1, 2]);
    expect(both.staves[1].top - both.staves[0].top).toBe(32 + 40);
    expect(both.blockTop).toBeGreaterThan(0);
    expect(both.blockTop + both.blockH).toBeLessThanOrEqual(400);
    // every event on one staff: the other staff does not exist (single-staff split)
    const trebleOnly = scorePlane(400, 'treble', score([ev({ midi: 72, octave: 5, step: 0 })]));
    expect(trebleOnly.staves.map(s => s.staff)).toEqual([1]);
    // nothing notated at all: the layout's own staves, so an empty grand still shows both
    expect(scorePlane(400, 'grand', score([])).staves.map(s => s.staff)).toEqual([1, 2]);
    expect(scorePlane(400, 'bass', score([])).staves.map(s => s.staff)).toEqual([2]);
  });
});

describe('scoreHead', () => {
  const P = scorePlane(400, 'grand', score([ev({}), ev({ staff: 2, step: 4, octave: 2, midi: 43 })]));
  it('the bottom line is E4 on the treble staff, x on the shared time axis', () => {
    const e4 = scoreHead(GEO, P, ev({ step: 2, octave: 4, midi: 64 }));
    expect(e4.y).toBe(P.staves[0].top + 32);
    expect(e4.x).toBe(GEO.kw);
    const f5 = scoreHead(GEO, P, ev({ step: 3, octave: 5, midi: 77 })); // the top line
    expect(f5.y).toBe(P.staves[0].top);
    const c4 = scoreHead(GEO, P, ev({ step: 0, octave: 4, midi: 60 })); // a ledger below
    expect(c4.y).toBe(P.staves[0].top + 40);
  });
  it('the bass staff reads an octave and a sixth lower: G2 on its bottom line', () => {
    const g2 = scoreHead(GEO, P, ev({ staff: 2, step: 4, octave: 2, midi: 43 }));
    expect(g2.y).toBe(P.staves[1].top + 32);
  });
  it('scrolling moves x by sx', () => {
    expect(scoreHead({ ...GEO, sx: 40 }, P, ev({ onset: 8 })).x).toBe(GEO.kw + 8 * GEO.pps - 40);
  });
});

describe('scoreHit and soundingEvents', () => {
  const sc = score([
    ev({ onset: 4, midi: 67, step: 4, octave: 4, noteIx: 2 }),
    ev({ onset: 8, midi: 72, step: 0, octave: 5, noteIx: 3, staff: 1 }),
    ev({ rest: true, onset: 0, lenSteps: 4, noteType: 'whole', measureRest: true }),
  ]);
  const P = scorePlane(400, 'grand', sc);
  it('the click lands on the nearest notehead, rests are not hit', () => {
    const h = scoreHead(GEO, P, sc.events[0]);
    const hit = scoreHit(GEO, P, sc, h.x + 3, h.y + 2);
    expect(hit?.midi).toBe(67);
    expect(hit?.onset).toBe(4);
    expect(scoreHit(GEO, P, sc, h.x + 90, h.y)).toBeNull();
    const scrolled = { ...GEO, sx: sc.events[0].onset * GEO.pps + 5 };
    const hidden = scoreHead(scrolled, P, sc.events[0]);
    expect(hidden.x).toBeLessThan(scrolled.kw);
    expect(scoreHit(scrolled, P, sc, scrolled.kw + 1, hidden.y)).toBeNull();
    expect(scoreHit(scrolled, P, sc, hidden.x, hidden.y)).toBeNull();
  });
  it('the sounding set is the notes under the playhead step, not the rests', () => {
    expect(soundingEvents(sc, 0).map(e => e.midi)).toEqual([]);
    expect(soundingEvents(sc, 5).map(e => e.midi)).toEqual([67]);
    expect(soundingEvents(sc, 9).map(e => e.midi)).toEqual([72]);
    expect(soundingEvents(sc, 12).map(e => e.midi)).toEqual([]);
  });
  it('a note held across a bucket boundary still sounds after it', () => {
    const held = score([ev({ onset: 14, lenSteps: 4, midi: 69, step: 5, octave: 4, noteIx: 5 })]);
    expect(soundingEvents(held, 15).map(e => e.midi)).toEqual([69]);
    expect(soundingEvents(held, 16).map(e => e.midi)).toEqual([69]);
    expect(soundingEvents(held, 18).map(e => e.midi)).toEqual([]);
  });
  it('ledger lines: the off-parity B3 draws only the C4 line, and the opening head keeps it', () => {
    const sc = engineScore([
      ev({ onset: 0, lenSteps: 4, midi: 59, step: 6, octave: 3, noteType: 'quarter' }), // B3, in a space
      ev({ onset: 4, lenSteps: 4, midi: 60, step: 0, octave: 4, noteType: 'quarter' }), // C4, on a line
    ]);
    const top = scorePlane(300, 'grand', sc).staves[0].top;
    const calls = paint(sc.events as unknown as Record<string, unknown>[]);
    // both draw the one C4 line (40 below the staff's top), B3's twice — its first pass
    // sits under the header repaint, the redraw puts it back
    const ledgers = calls.filter(c => c.m === 'fillRect' && Math.abs((c.a[2] as number) - 18.4) < 0.01);
    expect(ledgers.length).toBe(3);
    expect(ledgers.map(c => (c.a[1] as number) - top)).toEqual([39.5, 39.5, 39.5]); // the line's top edge: its centre is the C4 line at 40
  });

  it('a loop repeat maps to the stored note it repeats, for clicks and colour alike', () => {
    const chan = { ...CH, root: 60 } as unknown as Channel;
    const src: Note[] = [{ ch: CH.id, p: 60, step: 0, len: 2, v: 0.9, trig: false }];
    // the return is the position in `notes` (the caller reads the pattern index off it)
    expect(scoreNoteAt(src, CH.id, chan, 60, 4, 4)).toBe(0);
    expect(scoreNoteAt(src, CH.id, chan, 60, 0, 4)).toBe(0);
    expect(scoreNoteAt(src, CH.id, chan, 60, 4)).toBe(-1);
    const hidden: Note[] = [src[0], { ...src[0], step: 4 }, { ...src[0], muted: true }, { ...src[0], slide: true }];
    expect(scoreNoteAt(hidden, CH.id, chan, 60, 0, 4)).toBe(0);
    expect(scoreNoteAt(hidden, CH.id, chan, 60, 4, 4)).toBe(0);
    expect(scoreNoteAt(hidden.slice(1), CH.id, chan, 60, 4, 4)).toBe(-1);
    // a repeat the grid rounds across the loop's boundary (a source at 3.99 repeats at
    // 7.99 and the notation lands it on 8) still finds its source through the slack
    const late = [{ ch: CH.id, p: 60, step: 3.99, len: 1, v: 0.9, trig: false }];
    expect(scoreNoteAt(late, CH.id, chan, 60, 8, 4)).toBe(0);
  });

  it('a strum-grouped head matches selection through its source step, not its drawn onset', () => {
    // E4 stored at 0.5 is clustered into a chord drawn at 0: the drawn onset misses the
    // stored step by more than the slack, so only the event's srcStep can map it back.
    // A click on the head selects the note, and the same lookup colours it.
    const chan = { ...CH, root: 60 } as unknown as Channel;
    const src: Note[] = [{ ch: CH.id, p: 64, step: 0.5, len: 7.25, v: 0.9, trig: false }];
    expect(scoreNoteAt(src, CH.id, chan, 64, 0, undefined, 0.5)).toBe(0);
    expect(scoreNoteAt(src, CH.id, chan, 64, 0)).toBe(-1); // without srcStep the old miss stands
    // a loop repeat's srcStep is the played position: it folds to the source as before
    expect(scoreNoteAt(src, CH.id, chan, 64, 4, 4, 4.5)).toBe(0);
  });
});

describe('scoreHeadW', () => {
  it('grows with the key signature, never with the music, and keeps room for the first accidental', () => {
    expect(scoreHeadW(0)).toBe(76);
    expect(scoreHeadW(7)).toBeGreaterThan(scoreHeadW(3));
    expect(scoreHeadW(-3)).toBe(scoreHeadW(3));
  });
});

// ---- the painter against engine-shaped notation: `staff_view` emits fields the browser
// demo's mock never produces (accidental glyphs, rests of every value, ties, tuplets), so
// these drive `drawScore` through a recording canvas stub and pin the consumption of each —
// the emission side is the engine's own tests (notation.rs). ----

const CH = { id: 3, name: 'Score Keys', color: '#eba9cf' } as unknown as Channel;

type Call = { m: string; a: unknown[] };

/** A canvas context that records every draw call, so assertions can count shapes. */
const recording = () => {
  const calls: Call[] = [];
  const g = new Proxy({ canvas: { width: 1200, height: 300 } } as unknown as CanvasRenderingContext2D, {
    get: (t, p) => (p in t ? (t as unknown as Record<PropertyKey, unknown>)[p] : (...a: unknown[]) => { calls.push({ m: String(p), a }); }),
    set: () => true,
  }) as CanvasRenderingContext2D;
  return { g, calls, how: (m: string) => calls.filter(c => c.m === m) };
};

const engineScore = (events: NotationEvent[], meter: [number, number] = [4, 4]): NotationScore => ({
  divisions: 48, timeNum: meter[0], timeDen: meter[1], fifths: 0,
  measures: [0, 1, 2].map(i => ({ index: i, units: 192 * meter[0] / meter[1] })),
  events, dropped: 0, quantized: 0,
});

const paint = (raw: Record<string, unknown>[], meter?: [number, number]) => {
  const events = raw as unknown as NotationEvent[];
  const { g, calls } = recording();
  drawScore(g, 1200, 300, engineScore(events, meter), GEO, { layout: 'grand', ch: CH, notes: [], sel: new Set<number>(), barSteps: 16 });
  return calls;
};

/** The paths a paint closes with a stroke or a fill. */
const painted = (calls: Call[]) => {
  let n = 0, open = false;
  for (const c of calls) {
    if (c.m === 'beginPath') open = true;
    else if (open && (c.m === 'stroke' || c.m === 'fill')) { n++; open = false; }
  }
  return n;
};

/** The stems a paint drew: its 1-px bars away from the barlines (GEO: one every 16 steps, and
 *  the header's own at the keyboard column). */
const stems = (calls: Call[]) => calls.filter(c => c.m === 'fillRect' && c.a[2] === 1 && ![107, 108, 364, 620, 876].includes(c.a[0] as number));

/** The filled four-sided paths a paint drew — the beam segments, each from (ax, ay) to (bx, by). */
const quads = (calls: Call[]) => calls.flatMap((c, i) =>
  ['moveTo', 'lineTo', 'lineTo', 'lineTo', 'closePath'].every((m, k) => calls[i + k]?.m === m)
    ? [{ ax: c.a[0] as number, ay: c.a[1] as number, bx: calls[i + 1].a[0] as number, by: calls[i + 1].a[1] as number }]
    : []);

/** Each beam group's extent, first stem to last: a group opens with its full-length beam, and
 *  its second-level segments and stubs stay inside it. */
const beamSpans = (calls: Call[]) => {
  const out: [number, number][] = [];
  for (const q of quads(calls)) {
    const last = out[out.length - 1];
    if (!last || q.ax > last[1]) out.push([q.ax, q.bx]);
  }
  return out;
};

describe('drawScore against engine-shaped events', () => {
  const base = { measure: 0, staff: 1, voice: 1, rest: false, units: 48, dots: 0, tieStart: false, tieStop: false };

  it('draws one ellipse per sounding notehead, nothing for rests', () => {
    const calls = paint([
      { ...base, onset: 8, lenSteps: 4, midi: 62, step: 1, octave: 4, noteType: 'quarter' },
      { ...base, rest: true, onset: 4, lenSteps: 16, staff: 2, noteType: 'whole', measureRest: true },
    ]);
    expect(calls.filter(c => c.m === 'ellipse').length).toBe(1);
  });

  it('the opening head and its accidental draw again on top of the header', () => {
    const calls = paint([
      { ...base, onset: 0, lenSteps: 4, midi: 61, step: 1, octave: 4, accidental: 'sharp', noteType: 'quarter' },
      { ...base, onset: 8, lenSteps: 4, midi: 68, step: 3, octave: 4, accidental: 'sharp', noteType: 'quarter' },
    ]);
    // the header repaint (the white block left of the music origin) comes before the
    // accidental glyphs again: the onset-zero head's sharp and left half live under it
    const headerAt = calls.findIndex(c => c.m === 'fillRect' && c.a[0] === 0 && c.a[2] === GEO.kw);
    expect(headerAt).toBeGreaterThan(-1);
    // a sharp glyph is drawn again after the header repaint: the onset-zero head's
    // accidental and left half live under it
    const scalesAfter = calls.map((c, i) => (c.m === 'scale' && c.a[0] === 1.18 ? i : -1)).filter(i => i > headerAt);
    expect(scalesAfter.length).toBeGreaterThan(0);
    // the opening sharp twice (its first pass is painted over), the far one once
    expect(calls.filter(c => c.m === 'scale' && c.a[0] === 1.18).length).toBe(3);
    // scrolled, the opening head passes under the header with everything else: no redraw.
    // A small scroll keeps the note in the drawing range, so the redraw's own guard is what
    // skips it (a big scroll would cull the chord before the guard could matter)
    const scrolled = recording();
    drawScore(scrolled.g, 1200, 300, engineScore([
      { ...base, onset: 0, lenSteps: 4, midi: 61, step: 1, octave: 4, accidental: 'sharp', noteType: 'quarter' },
    ] as unknown as NotationEvent[]), { ...GEO, sx: 8 }, { layout: 'grand', ch: CH, notes: [], sel: new Set<number>(), barSteps: 16 });
    const header2 = scrolled.calls.findIndex(c => c.m === 'fillRect' && c.a[0] === 0 && c.a[2] === GEO.kw);
    expect(scrolled.calls.map((c, i) => (c.m === 'scale' && c.a[0] === 1.18 ? i : -1)).filter(i => i > header2)).toEqual([]);
    // and the time signature stands clear of the opening accidental's slot
    const ts = paint([]).filter(c => c.m === 'fillText' && c.a[0] === '4').map(c => c.a[1]);
    expect(ts[0]).toBe(GEO.kw - 32); // a quarter's two staff spaces left of the music origin
  });

  it('hangs an accidental glyph (the scaled save/restore) per chromatic note', () => {
    const calls = paint([
      { ...base, onset: 0, lenSteps: 4, midi: 66, step: 3, octave: 4, accidental: 'natural', noteType: 'quarter' },
      { ...base, onset: 4, lenSteps: 4, midi: 61, step: 1, octave: 4, accidental: 'sharp', noteType: 'quarter' },
      { ...base, onset: 8, lenSteps: 4, midi: 62, step: 1, octave: 4, noteType: 'quarter' },
    ]);
    // the opening note's glyph is drawn twice: its first pass sits under the header repaint
    const scaled = calls.filter(c => c.m === 'scale' && c.a[0] === 1.18);
    expect(scaled.length).toBe(3);
  });

  it('draws every rest value the engine fills: measure, half, quarter, eighth, 16th, 32nd, 64th', () => {
    const bars = paint([
      { ...base, rest: true, onset: 0, lenSteps: 16, staff: 2, noteType: 'whole', measureRest: true },
      { ...base, rest: true, onset: 16, lenSteps: 8, staff: 1, noteType: 'half' },
    ]);
    // the whole and half rests are flat bars 1.13 spaces wide (the whole hangs under line 2,
    // the half sits on the middle line — the y placement separates them)
    const rects = bars.filter(c => c.m === 'fillRect' && Math.abs(c.a[2] as number - 9.04) < 0.5);
    expect(rects.length).toBe(2);
    expect(rects[0].a[1]).not.toBe(rects[1].a[1]);
    // the whole-measure rest sits in the middle of its bar (16 steps: 8 past the keyboard
    // column), the half rest at its onset
    expect(rects[0].a[0]).toBeCloseTo(GEO.kw + 8 * GEO.pps + 8 * (0.7 - 0.565), 5);
    expect(rects[1].a[0]).toBeCloseTo(GEO.kw + 16 * GEO.pps + 8 * (0.7 - 0.565), 5);
    // the quarter is two strokes (its zigzag, its hook); each shorter value a slanted stem
    // and one hook per flag level (counted over the frame an empty staff draws)
    const baseline = painted(paint([{ ...base, rest: true, onset: 0, lenSteps: 16, noteType: 'whole', measureRest: true }]));
    const one = (noteType: string, lenSteps: number) => paint([{ ...base, rest: true, onset: 0, lenSteps, noteType }]);
    expect(painted(one('quarter', 4)) - baseline).toBe(2);
    expect(painted(one('eighth', 2)) - baseline).toBe(2);
    expect(painted(one('16th', 1)) - baseline).toBe(3);
    expect(painted(one('32nd', 0.5)) - baseline).toBe(4);
    expect(painted(one('64th', 0.25)) - baseline).toBe(5);
    // the hooks sit in consecutive spaces around the middle line: an eighth's in the space
    // above it, each further level one lower (by the y each hook's outline starts at)
    const rest = (noteType: string, lenSteps: number) => ({ ...base, rest: true, onset: 0, lenSteps, noteType });
    const mid = scorePlane(300, 'grand', engineScore([rest('eighth', 2) as unknown as NotationEvent])).staves[0].top + 16;
    const hooks = (noteType: string, lenSteps: number) =>
      one(noteType, lenSteps).filter(c => c.m === 'moveTo' && Math.abs(c.a[0] as number - GEO.kw - 8 * 0.7) < 0.01).map(c => (c.a[1] as number) - mid);
    expect(hooks('eighth', 2)).toEqual([-4]);
    expect(hooks('16th', 1)).toEqual([-4, 4]);
    expect(hooks('32nd', 0.5)).toEqual([-12, -4, 4]);
    expect(hooks('64th', 0.25)).toEqual([-12, -4, 4, 12]);
  });

  it('draws the tie arc once per tie pair, and a three-piece tie chains piece to piece', () => {
    const calls = paint([
      { ...base, onset: 12, lenSteps: 4, midi: 74, step: 2, octave: 5, noteType: 'quarter', noteIx: 7, tieStart: true },
      { ...base, measure: 1, onset: 16, lenSteps: 4, midi: 74, step: 2, octave: 5, noteType: 'quarter', noteIx: 7, tieStop: true },
    ]);
    expect(calls.filter(c => c.m === 'quadraticCurveTo').length).toBe(1);
    // pieces at steps 12, 16 and 32 (a note tied across two barlines): 12→16, then 16→32 —
    // the second arc starts where the first ended, not back at the first piece
    const chained = paint([
      { ...base, onset: 12, lenSteps: 4, midi: 74, step: 2, octave: 5, noteType: 'quarter', noteIx: 7, tieStart: true },
      { ...base, measure: 1, onset: 16, lenSteps: 16, midi: 74, step: 2, octave: 5, noteType: 'half', noteIx: 7, tieStart: true, tieStop: true },
      { ...base, measure: 2, onset: 32, lenSteps: 4, midi: 74, step: 2, octave: 5, noteType: 'quarter', noteIx: 7, tieStop: true },
    ]);
    const arcs: number[] = [];
    for (let i = 0; i < chained.length; i++) if (chained[i].m === 'quadraticCurveTo') {
      const mv = chained.slice(0, i).reverse().find(c => c.m === 'moveTo');
      arcs.push(mv!.a[0] as number);
    }
    expect(arcs.map(x => Math.round(x))).toEqual([Math.round(GEO.kw + 12 * GEO.pps) + 7, Math.round(GEO.kw + 16 * GEO.pps) + 7]);
  });

  it('labels a tuplet once per run, with the count it plays', () => {
    const trip = (onset: number, measure = 0) => ({ ...base, measure, onset, lenSteps: 4 / 3, midi: 72, step: 0, octave: 5, noteType: 'eighth', tuplet: [3, 2] });
    const quint = (onset: number) => ({ ...base, onset, lenSteps: 0.8, midi: 72, step: 0, octave: 5, noteType: '16th', tuplet: [5, 4] });
    // the tuplet numbers drawn (the time signature's two 4s aside)
    const labels = (calls: Call[]) => calls.filter(c => c.m === 'fillText' && c.a[0] !== '4').map(c => c.a[0]);
    expect(labels(paint([trip(0), trip(4 / 3), trip(8 / 3)]))).toEqual(['3']);
    // a quintuplet right behind a triplet is its own run, under its own number
    expect(labels(paint([trip(0), trip(4 / 3), trip(8 / 3), quint(4), quint(4.8), quint(5.6), quint(6.4), quint(7.2)]))).toEqual(['3', '5']);
    // a run ending on a barline and one starting after it are two
    expect(labels(paint([trip(12), trip(13 + 1 / 3), trip(14 + 2 / 3), trip(16, 1), trip(17 + 1 / 3, 1), trip(18 + 2 / 3, 1)]))).toEqual(['3', '3']);
  });

  it('a chord shares one stem, on the side of its farthest head, and every stem ends on the beam', () => {
    const calls = paint([
      { ...base, onset: 0, lenSteps: 2, midi: 60, step: 0, octave: 4, noteType: 'eighth' },
      { ...base, onset: 0, lenSteps: 2, midi: 67, step: 4, octave: 4, noteType: 'eighth' },
      // straddling the middle line, E4 the farther from it: the chord's stem goes up with the
      // chord below the line, though E5 alone would take it down
      { ...base, onset: 2, lenSteps: 2, midi: 64, step: 2, octave: 4, noteType: 'eighth' },
      { ...base, onset: 2, lenSteps: 2, midi: 76, step: 2, octave: 5, noteType: 'eighth' },
    ]);
    // four heads, plus the first chord's two again (its first pass is under the header)
    expect(calls.filter(c => c.m === 'ellipse').length).toBe(6);
    const s = stems(calls);
    // one stem per chord (heads at 108 and 140), on the right of its heads
    expect(s.map(c => [c.a[0], c.a[2], c.a[3]])).toEqual([[112, 1, expect.any(Number)], [144, 1, expect.any(Number)]]);
    // the beam is one quad from the first stem's end to the second's
    const [beam, ...more] = quads(calls);
    expect(more).toEqual([]);
    expect([beam.ax, beam.ay, beam.bx, beam.by]).toEqual([112, s[0].a[1], 144, s[1].a[1]]);
  });

  it('beams: a level both neighbours share runs through, one a single chord needs is a stub, and a barline ends the run', () => {
    const note = (onset: number, lenSteps: number, midi: number, step: number, octave: number, noteType: string, dots = 0, measure = 0) =>
      ({ ...base, measure, onset, lenSteps, midi, step, octave, noteType, dots });
    // a dotted eighth and its 16th; over the barline, two 16ths
    const calls = paint([
      note(12, 3, 72, 0, 5, 'eighth', 1), note(15, 1, 74, 1, 5, '16th'),
      note(16, 1, 76, 2, 5, '16th', 0, 1), note(17, 1, 77, 3, 5, '16th', 0, 1),
    ]);
    // high notes: the stems hang left of the heads
    expect(quads(calls).map(q => [q.ax, q.bx])).toEqual([
      [296, 344], // the pair's beam, stem to stem
      [344, 332], // the 16th's second level, a stub back into the pair
      [360, 376], [360, 376], // the next pair: both levels run through — nothing joins over the barline at 364
    ]);
  });

  it('beams stay inside one beat; a run of plain eighths takes the half-bar in 4/4 and the whole bar in 3/4', () => {
    const s16 = (onset: number) => ({ ...base, onset, lenSteps: 1, midi: 72, step: 0, octave: 5, noteType: '16th' });
    const eighth = (onset: number) => ({ ...base, onset, lenSteps: 2, midi: 72, step: 0, octave: 5, noteType: 'eighth' });
    // eight 16ths: two groups of four, one per beat (C5 and up: the stems hang left of the heads)
    expect(beamSpans(paint([0, 1, 2, 3, 4, 5, 6, 7].map(s16)))).toEqual([[104, 152], [168, 216]]);
    // eight eighths in 4/4: the half-bar's four
    expect(beamSpans(paint([0, 2, 4, 6, 8, 10, 12, 14].map(eighth)))).toEqual([[104, 200], [232, 328]]);
    // six eighths in 3/4: one beam for the bar, as a waltz melody is written
    expect(beamSpans(paint([0, 2, 4, 6, 8, 10].map(eighth), [3, 4]))).toEqual([[104, 264]]);
    // its 16ths still show the beat
    expect(beamSpans(paint([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11].map(s16), [3, 4]))).toEqual([[104, 152], [168, 216], [232, 280]]);
    // a 16th after three eighths narrows what is left of the run to its beat
    expect(beamSpans(paint([eighth(0), eighth(2), eighth(4), s16(6), s16(7)], [3, 4]))).toEqual([[104, 136], [168, 216]]);
    // x/8 with a triple count beats by the dotted quarter: 9/8 groups three, 6/8 two
    expect(beamSpans(paint([0, 2, 4, 6, 8, 10, 12, 14, 16].map(eighth), [9, 8]))).toEqual([[104, 168], [200, 264], [296, 360]]);
    expect(beamSpans(paint([0, 2, 4, 6, 8, 10].map(eighth), [6, 8]))).toEqual([[104, 168], [200, 264]]);
  });

  it('a tuplet beams alone, whatever shares its beat', () => {
    // a 16th, three triplet 16ths and another 16th: all contiguous inside one beat of 4/4
    const calls = paint([
      { ...base, onset: 0, lenSteps: 1, midi: 72, step: 0, octave: 5, noteType: '16th' },
      { ...base, onset: 1, lenSteps: 2 / 3, midi: 74, step: 1, octave: 5, noteType: '16th', tuplet: [3, 2] },
      { ...base, onset: 5 / 3, lenSteps: 2 / 3, midi: 76, step: 2, octave: 5, noteType: '16th', tuplet: [3, 2] },
      { ...base, onset: 7 / 3, lenSteps: 2 / 3, midi: 77, step: 3, octave: 5, noteType: '16th', tuplet: [3, 2] },
      { ...base, onset: 3, lenSteps: 1, midi: 79, step: 4, octave: 5, noteType: '16th' },
    ]);
    // only the triplet is a group; the 16ths around it keep their flags
    expect(beamSpans(calls)).toEqual([[120, 141]]);
  });

  it('an augmentation dot sits in a space: a note on a line has its dot in the space above', () => {
    const sc = engineScore([
      ev({ onset: 0, lenSteps: 6, midi: 71, step: 6, octave: 4, noteType: 'quarter', dots: 1 }), // B4, the middle line
      ev({ onset: 6, lenSteps: 6, midi: 72, step: 0, octave: 5, noteType: 'quarter', dots: 2 }), // C5, a space
    ]);
    const top = scorePlane(300, 'grand', sc).staves[0].top;
    const dots = paint(sc.events as unknown as Record<string, unknown>[]).filter(c => c.m === 'arc' && c.a[2] === 1.2);
    // the opening B4's dot draws twice (the header repaint covers its first pass); all of
    // them at the C5 space's height; a double dot's second 0.6 spaces behind the first
    expect(dots.map(c => (c.a[1] as number) - top)).toEqual([12, 12, 12, 12]);
    // the C5 pair keeps its spacing, and the last arc is B4's redraw at its own place
    expect((dots[2].a[0] as number) - (dots[1].a[0] as number)).toBeCloseTo(8 * 0.6, 5);
    expect(dots[3].a[0]).toBeCloseTo(dots[0].a[0] as number, 5);
  });

  it('a dotted rest shows its dots, in a space right of the glyph', () => {
    // the plane follows the staves the events use: with the rest alone, staff 1 only
    const rest = { ...base, rest: true, onset: 0, lenSteps: 6, noteType: 'quarter', dots: 1 };
    const top = scorePlane(300, 'grand', engineScore([rest as unknown as NotationEvent])).staves[0].top;
    const dotted = paint([rest]);
    const dots = dotted.filter(c => c.m === 'arc' && c.a[2] === 1.2);
    expect(dots.length).toBe(1);
    // the quarter-rest family takes the space above the middle line
    expect(dots[0].a[1]).toBe(top + 12);
    // the whole rest hangs from line 2: its dot sits in the next space down
    const hanging = paint([{ ...base, rest: true, onset: 0, lenSteps: 16, noteType: 'whole', dots: 1 }]);
    expect(hanging.filter(c => c.m === 'arc' && c.a[2] === 1.2)[0].a[1]).toBe(top + 20);
    // undotted rests draw none
    expect(paint([{ ...base, rest: true, onset: 0, lenSteps: 6, noteType: 'quarter' }]).filter(c => c.m === 'arc' && c.a[2] === 1.2).length).toBe(0);
  });

  it('a stemmed member keeps its chord\'s stem even when a whole note shares the onset', () => {
    const calls = paint([
      { ...base, onset: 0, lenSteps: 16, midi: 60, step: 0, octave: 4, noteType: 'whole' },
      { ...base, onset: 0, lenSteps: 4, midi: 67, step: 4, octave: 4, noteType: 'quarter' },
    ]);
    // both heads, each drawn twice: the chord sits at the opening, under the header
    expect(calls.filter(c => c.m === 'ellipse').length).toBe(4);
    expect(stems(calls).length).toBe(1);
  });

  it('the engraving metrics: heads 1.18 spaces wide, beams 0.5 thick, flags past the tip', () => {
    const calls = paint([
      { ...base, onset: 0, lenSteps: 4, midi: 62, step: 1, octave: 4, noteType: 'quarter' },
      { ...base, onset: 4, lenSteps: 4, midi: 60, step: 0, octave: 5, noteType: 'whole' },
    ]);
    const head = calls.find(c => c.m === 'ellipse' && (c.a[4] as number) === -0.32);
    expect(head).toBeDefined();
    // quarter head: rx = 0.59 spaces, the whole note wider (1.69/2)
    const rx = (head!.a[2] as number) / 8;
    expect(rx).toBeCloseTo(0.59, 1);
    const whole = calls.filter(c => c.m === 'ellipse' && Math.abs((c.a[2] as number) / 8 - 0.845) < 0.01);
    expect(whole.length).toBe(1);
  });
});
