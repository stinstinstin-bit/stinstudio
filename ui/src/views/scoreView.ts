// The Piano Roll's Score view (issue #540, part 2): one channel's played notes as notation on
// the same time axis as the roll — measure 1 stays where the bar ruler's "1" is, the playhead
// keeps its line. Read-only in this pass: a click selects the note under a notehead. The
// notation itself is the engine's (notation.rs `notate_split` via the `staff_view` read);
// this file only draws what it says, with hand-drawn glyphs so no music font is needed.
import { skin } from '../lib/color';
import { rgba, T, theme, font } from '../ui/theme';
import type { Channel, Id, Note, NotationEvent, NotationScore } from '../api/types';
import { keyOf } from '../lib/pattern';
import { rollPalette, rollX, type RollGeo } from './patternDraw';

/** Staff line gap (px): a staff is 32 px tall, a grand staff 104 with the separation. */
const GAP = 8, STAFF_H = GAP * 4, STAFF_SEP = 40;
/** One diatonic position: letter 0 = C … 6 = B, so E4 = 30 (the treble staff's bottom line)
 *  and G2 = 18 (the bass staff's). Every y on a staff hangs off its bottom line. */
const dia = (letter: number, octave: number) => octave * 7 + letter;
const TREBLE_BOTTOM = dia(2, 4), BASS_BOTTOM = dia(4, 2);
const TREBLE_MID = dia(6, 4), BASS_MID = dia(1, 3); // B4 / D3: stems flip at the middle line
/** Key-signature accidental width (px): up to seven of them between clef and time signature. */
const KS_W = 8;
/** The fixed header's width past the keyboard column: brace, clef, key signature, time signature. */
/** The header's width: clefs, key and time signature, plus room for the first note's
 *  accidental — it sits left of a head that opens at the header's edge. */
export const scoreHeadW = (fifths: number) => 36 + (fifths ? Math.abs(fifths) * KS_W + 4 : 0) + 24 + GAP * 2;

/** The staves drawn for a layout: the ones events sit on, or — with nothing notated at all —
 *  the layout's own. An empty grand shows both staves, an empty Treble just the treble. */
function stavesOf(layout: 'grand' | 'treble' | 'bass', score: NotationScore): (1 | 2)[] {
  const used = new Set(score.events.map(e => e.staff));
  const both: (1 | 2)[] = [1, 2];
  return layout === 'grand' ? (used.size ? both.filter(s => used.has(s)) : both) : layout === 'treble' ? [1] : [2];
}

export interface ScorePlane {
  /** The staves drawn, top first, each placed: `top` is its top line's y. */
  staves: { staff: 1 | 2; top: number; bottomD: number; midD: number }[];
  /** The block's height and top (the barlines and the brace span it). */
  blockH: number; blockTop: number;
}
/** Vertical placement: the block is centred in the canvas (a single staff when that is all
 *  the layout or the music uses). Pure, so hit tests read the same geometry the painter drew. */
let planeCache: { score: NotationScore; layout: string; h: number; plane: ScorePlane } | null = null;

/** The staves the layout draws for `H`, cached per (score, layout, height): the playhead's
 *  frame task asks for it every frame while notes sound, and the answer only changes when
 *  the score re-reads. */
export function scorePlane(H: number, layout: 'grand' | 'treble' | 'bass', score: NotationScore): ScorePlane {
  if (planeCache?.score === score && planeCache.layout === layout && planeCache.h === H) return planeCache.plane;
  const plane = scorePlaneUncached(H, layout, score);
  planeCache = { score, layout, h: H, plane };
  return plane;
}

function scorePlaneUncached(H: number, layout: 'grand' | 'treble' | 'bass', score: NotationScore): ScorePlane {
  const staves = stavesOf(layout, score);
  const blockH = staves.length * STAFF_H + (staves.length - 1) * STAFF_SEP;
  const blockTop = Math.max(6, Math.round((H - blockH) / 2));
  return {
    staves: staves.map((staff, i) => ({
      staff, top: blockTop + i * (STAFF_H + STAFF_SEP),
      bottomD: staff === 1 ? TREBLE_BOTTOM : BASS_BOTTOM,
      midD: staff === 1 ? TREBLE_MID : BASS_MID,
    })),
    blockH, blockTop,
  };
}

const diaOf = (e: NotationEvent) => dia(e.step ?? 0, e.octave ?? 4);
/** A notehead's centre: x on the shared time axis, y on its staff (a diatonic half-gap per step). */
export const scoreHead = (G: RollGeo, P: ScorePlane, e: NotationEvent) => {
  const s = P.staves.find(s => s.staff === e.staff) ?? P.staves[0];
  return { x: rollX(G, e.onset), y: s.top + STAFF_H - (diaOf(e) - s.bottomD) * (GAP / 2) };
};

/** The pattern note a notated event came from: same pitch, and the event's onset — quantized
 *  onto the engine's 48-unit division by the notation — at or inside the note's span. The
 *  quantization can move the drawn onset up to half a division (1/8 of a 1/16 step) off the
 *  stored start, so the match tolerates that much in both directions instead of the roll's
 *  exact-hit epsilon (an Alt-placed note at step 0.21875 notates at 0.25 and would not be
 *  found by `noteAt`, which the click and the selection colouring share). */
const QUANT_SLACK = 0.26;
export function scoreNoteAt(notes: readonly Note[], ch: Id, chan: Channel | undefined, midi: number, onset: number, loop?: number, src?: number): number {
  // A strum group draws every member on the chord's earliest onset, so a drawn head can
  // sit steps away from its stored note — far beyond any slack. Events carry the step the
  // note started at before normalization (`srcStep`); when present it, not the drawn
  // onset, is what matches selection.
  const at = src ?? onset;
  // a channel loop's repeats are played notes without their own pattern note: a head at
  // step 4 of a four-step loop is the stored note at step 0, so the fold maps clicks and
  // selection colour back to the source. The notation grid can round a repeat across the
  // loop's boundary (a repeat at 7.99 lands on 8), so the folded tries also reach a
  // quantization slack to each side of the fold.
  const fold = (t: number, span: number) => ((t % span) + span) % span;
  for (const t of loop && at >= loop
    ? [at, fold(at, loop), fold(at - QUANT_SLACK, loop), fold(at + QUANT_SLACK, loop)]
    : [at]) {
    for (let i = notes.length - 1; i >= 0; i--) {
      const n = notes[i];
      // Only notes which can produce a score event are eligible for selection.
      if (n.ch !== ch || n.muted || n.slide || (loop != null && loop > 0 && n.step >= loop - 1e-4)) continue;
      const start = keyOf(n, chan) === midi ? n.step : -1;
      if (start < 0) continue;
      if (t >= start - QUANT_SLACK && t < start + Math.max(n.len, QUANT_SLACK)) return i;
    }
  }
  return -1;
}

/** Sounding lookups bucket events by 4-beat span, built once per score: the playhead's
 *  frame task runs every frame, so it touches one small bucket instead of the whole score. */
const BUCKET_STEPS = 16;
let soundingIndex: { score: NotationScore; buckets: Map<number, NotationEvent[]> } | null = null;

/** The events sounding at `step` (the playhead's beat in steps), noteheads only. */
export function soundingEvents(score: NotationScore, step: number): NotationEvent[] {
  if (soundingIndex?.score !== score) {
    const buckets = new Map<number, NotationEvent[]>();
    for (const e of score.events) {
      if (e.rest || e.lenSteps <= 0) continue;
      const from = Math.floor(Math.max(0, e.onset) / BUCKET_STEPS);
      const to = Math.floor((e.onset + e.lenSteps - 1e-6) / BUCKET_STEPS);
      for (let b = from; b <= to; b++) {
        let list = buckets.get(b);
        if (!list) buckets.set(b, (list = []));
        list.push(e);
      }
    }
    soundingIndex = { score, buckets };
  }
  return (soundingIndex.buckets.get(Math.floor(Math.max(0, step) / BUCKET_STEPS)) ?? [])
    .filter(e => e.onset <= step && step < e.onset + e.lenSteps);
}

/** The notehead nearest (x, y) within reach, for click-to-select. */
export function scoreHit(G: RollGeo, P: ScorePlane, score: NotationScore, x: number, y: number): { onset: number; midi: number; noteIx: number | null; src?: number } | null {
  // The fixed clef/key header covers scrolled notes and is not a notehead hit area.
  if (x < G.kw) return null;
  let best: { onset: number; midi: number; noteIx: number | null; src?: number } | null = null, bestD = 18 * 18;
  for (const e of score.events) {
    if (e.rest || e.step == null) continue;
    const h = scoreHead(G, P, e), dx = x - h.x, dy = y - h.y, d = dx * dx + dy * dy;
    if (h.x < G.kw) continue;
    if (d < bestD) { bestD = d; best = { onset: e.onset, midi: e.midi ?? 60, noteIx: e.noteIx ?? null, src: e.srcStep }; }
  }
  return best;
}

// ---- glyphs (the clefs are traced from Wikimedia's public-domain engraving SVGs —
// File:Treble clef.svg, File:Bass clef.svg — mapped onto the staff at draw time through their
// measured bounds; a Path2D-capable browser fills them, an old one uses the hand paths) -----

/** The treble (G) clef outline and its bounds inside the source viewBox. */
const GCLEF_D = "M 2002,7851 C 1941,7868 1886,7906 1835,7964 C 1784,8023 1759,8088 1759,8158 C 1759,8202 1774,8252 1803,8305 C 1832,8359 1876,8398 1933,8423 C 1952,8427 1961,8437 1961,8451 C 1961,8456 1954,8461 1937,8465 C 1846,8442 1771,8393 1713,8320 C 1655,8246 1625,8162 1623,8066 C 1626,7963 1657,7867 1716,7779 C 1776,7690 1853,7627 1947,7590 L 1878,7235 C 1724,7363 1599,7496 1502,7636 C 1405,7775 1355,7926 1351,8089 C 1353,8162 1368,8233 1396,8301 C 1424,8370 1466,8432 1522,8489 C 1635,8602 1782,8661 1961,8667 C 2022,8663 2087,8652 2157,8634 L 2002,7851 z M 2074,7841 L 2230,8610 C 2384,8548 2461,8413 2461,8207 C 2452,8138 2432,8076 2398,8021 C 2365,7965 2321,7921 2265,7889 C 2209,7857 2146,7841 2074,7841 z M 1869,6801 C 1902,6781 1940,6746 1981,6697 C 2022,6649 2062,6592 2100,6528 C 2139,6463 2170,6397 2193,6330 C 2216,6264 2227,6201 2227,6143 C 2227,6118 2225,6093 2220,6071 C 2216,6035 2205,6007 2186,5988 C 2167,5970 2143,5960 2113,5960 C 2053,5960 1999,5997 1951,6071 C 1914,6135 1883,6211 1861,6297 C 1838,6384 1825,6470 1823,6557 C 1828,6656 1844,6737 1869,6801 z M 1806,6859 C 1761,6697 1736,6532 1731,6364 C 1732,6256 1743,6155 1764,6061 C 1784,5967 1813,5886 1851,5816 C 1888,5746 1931,5693 1979,5657 C 2022,5625 2053,5608 2070,5608 C 2083,5608 2094,5613 2104,5622 C 2114,5631 2127,5646 2143,5666 C 2262,5835 2322,6039 2322,6277 C 2322,6390 2307,6500 2277,6610 C 2248,6719 2205,6823 2148,6920 C 2090,7018 2022,7103 1943,7176 L 2024,7570 C 2068,7565 2098,7561 2115,7561 C 2191,7561 2259,7577 2322,7609 C 2385,7641 2439,7684 2483,7739 C 2527,7793 2561,7855 2585,7925 C 2608,7995 2621,8068 2621,8144 C 2621,8262 2590,8370 2528,8467 C 2466,8564 2373,8635 2248,8681 C 2256,8730 2270,8801 2291,8892 C 2311,8984 2326,9057 2336,9111 C 2346,9165 2350,9217 2350,9268 C 2350,9347 2331,9417 2293,9479 C 2254,9541 2202,9589 2136,9623 C 2071,9657 1999,9674 1921,9674 C 1811,9674 1715,9643 1633,9582 C 1551,9520 1507,9437 1503,9331 C 1506,9284 1517,9240 1537,9198 C 1557,9156 1584,9122 1619,9096 C 1653,9069 1694,9055 1741,9052 C 1780,9052 1817,9063 1852,9084 C 1886,9106 1914,9135 1935,9172 C 1955,9209 1966,9250 1966,9294 C 1966,9353 1946,9403 1906,9444 C 1866,9485 1815,9506 1754,9506 L 1731,9506 C 1770,9566 1834,9597 1923,9597 C 1968,9597 2014,9587 2060,9569 C 2107,9550 2146,9525 2179,9493 C 2212,9461 2234,9427 2243,9391 C 2260,9350 2268,9293 2268,9222 C 2268,9174 2263,9126 2254,9078 C 2245,9031 2231,8968 2212,8890 C 2193,8813 2179,8753 2171,8712 C 2111,8727 2049,8735 1984,8735 C 1875,8735 1772,8713 1675,8668 C 1578,8623 1493,8561 1419,8481 C 1346,8401 1289,8311 1248,8209 C 1208,8108 1187,8002 1186,7892 C 1190,7790 1209,7692 1245,7600 C 1281,7507 1327,7419 1384,7337 C 1441,7255 1500,7180 1561,7113 C 1623,7047 1704,6962 1806,6859 z ";
const GCLEF_BOX = [1186, 5608, 1435, 4066];
/** The bass (F) clef outline and its bounds. */
const FCLEF_D = "M 1239,8245 C 1397,8138 1515,8057 1591,8001 C 1667,7946 1747,7877 1829,7795 C 1911,7713 1980,7620 2036,7517 C 2080,7441 2118,7353 2149,7253 C 2180,7154 2196,7058 2199,6967 C 2199,6882 2188,6801 2165,6725 C 2143,6648 2105,6585 2051,6534 C 1997,6484 1927,6459 1840,6459 C 1756,6459 1677,6476 1603,6509 C 1530,6543 1478,6597 1449,6673 C 1449,6680 1445,6689 1439,6702 C 1441,6718 1449,6730 1464,6739 C 1479,6748 1492,6752 1504,6752 C 1510,6752 1527,6749 1553,6743 C 1580,6737 1602,6733 1620,6733 C 1673,6733 1720,6752 1763,6789 C 1805,6826 1826,6871 1826,6924 C 1826,6962 1815,6998 1794,7031 C 1773,7064 1744,7091 1707,7110 C 1670,7130 1629,7139 1585,7139 C 1505,7139 1437,7115 1381,7066 C 1326,7016 1298,6953 1298,6874 C 1298,6773 1329,6686 1390,6612 C 1452,6538 1530,6483 1626,6446 C 1721,6408 1817,6390 1915,6390 C 2022,6390 2124,6417 2219,6472 C 2315,6526 2390,6601 2446,6694 C 2502,6788 2531,6888 2531,6996 C 2531,7188 2467,7366 2339,7531 C 2211,7696 2053,7839 1864,7961 C 1738,8044 1534,8156 1253,8297 L 1239,8245 z M 2628,6698 C 2628,6662 2641,6632 2667,6608 C 2692,6583 2723,6571 2760,6571 C 2792,6571 2822,6585 2849,6612 C 2876,6638 2889,6669 2889,6703 C 2889,6739 2875,6770 2849,6795 C 2821,6819 2790,6831 2755,6831 C 2718,6831 2688,6819 2664,6792 C 2640,6766 2628,6735 2628,6698 z M 2628,7222 C 2628,7186 2641,7155 2665,7131 C 2690,7106 2721,7094 2760,7094 C 2792,7094 2821,7107 2849,7134 C 2875,7161 2889,7190 2889,7222 C 2889,7261 2876,7292 2851,7317 C 2825,7342 2795,7355 2760,7355 C 2721,7355 2690,7342 2665,7318 C 2641,7294 2628,7262 2628,7222 z ";
const FCLEF_BOX = [1239, 6390, 1650, 1907];

/** The accidental glyph `e` shows, drawn at (x, y) centre — a sharp, a flat or a natural. */
function drawAccidental(g: CanvasRenderingContext2D, kind: NonNullable<NotationEvent['accidental']>, x: number, y: number, color: string) {
  g.strokeStyle = skin(color); g.fillStyle = skin(color);
  g.save();
  g.translate(x, y); g.scale(1.18, 1.18);
  g.lineWidth = 1.1; g.beginPath();
  if (kind === 'sharp') {
    for (const dx of [-1.6, 1.6]) { g.moveTo(dx - 0.7, -4.4); g.lineTo(dx + 0.7, 4.4); }
    for (const dy of [-1.8, 1.8]) { g.moveTo(-3.2, dy - 0.9); g.lineTo(3.2, dy - 1.9); }
    g.stroke();
  } else if (kind === 'flat') {
    g.moveTo(-0.6, -4.8); g.lineTo(-0.6, 4.6);
    g.stroke();
    g.beginPath(); g.moveTo(-0.6, 0.4);
    g.bezierCurveTo(3.6, -1.4, 3.4, 3.4, -0.6, 4.4);
    g.stroke();
  } else { // natural: the two verticals restore, the slants say "back to the key's own"
    g.moveTo(-1.8, -4.2); g.lineTo(-1.8, 4.2);
    g.moveTo(1.8, -4.2); g.lineTo(1.8, 4.2);
    g.moveTo(-1.8, -1.2); g.lineTo(1.8, -2.6);
    g.moveTo(-1.8, 2.6); g.lineTo(1.8, 1.2);
    g.stroke();
  }
  g.restore();
}

/** One flag of a stem: a broad pennant from the tip, at `k` (0, 1, …) of the stack. Up-stem
 *  flags hang downward from the tip, as engraved (the reference sheet's eighth notes), and
 *  down-stem flags mirror them; each further flag of the stack starts further along the stem.
 *  The ribbon is widest just under the tip (nearly half a space at the stem) and tapers to a
 *  point ~2.4 spaces down, matching the reference flag's silhouette. */
function drawFlag(g: CanvasRenderingContext2D, x: number, y: number, up: boolean, k: number, color: string) {
  const hang = up ? 1 : -1;
  const fy = y + hang * k * GAP * 0.8;
  const w = GAP * 1.06, reach = GAP * 2.4;
  g.fillStyle = skin(color);
  g.beginPath();
  g.moveTo(x - 0.5, fy);
  g.bezierCurveTo(x + w * 0.85, fy + hang * reach * 0.08, x + w, fy + hang * reach * 0.42, x + w * 0.6, fy + hang * reach);
  g.bezierCurveTo(x + w * 0.92, fy + hang * reach * 0.58, x + w * 0.6, fy + hang * reach * 0.3, x - 0.5, fy + hang * reach * 0.4);
  g.closePath(); g.fill();
}

/** The flags a note type carries: its beam levels, and the hooks of the rest of its value. */
const BEAM_LEVELS: Record<string, number> = { eighth: 1, '16th': 2, '32nd': 3, '64th': 4 };

/** A rest, drawn at `x` on `s`'s staff, to engraving proportions (the whole rest 1.13 spaces
 *  wide hangs under the 2nd line from the top, the half sits on the middle one; the quarter's
 *  zigzag-and-hook stands some 4.3 spaces tall centred on the middle line; the eighth and
 *  shorter are a slanted stem carrying one hook a flag level — the eighth's hangs in the
 *  third space, a 16th's second one in the second, a 32nd's also in the fourth and a 64th's
 *  also in the first, so the stack stays centred on the middle line). */
function drawRest(g: CanvasRenderingContext2D, e: NotationEvent, x: number, s: ScorePlane['staves'][number], color: string) {
  g.fillStyle = skin(color); g.strokeStyle = skin(color);
  const mid = s.top + GAP * 2;
  const t = e.noteType;
  if (e.measureRest || t === 'whole' || t === 'breve') {
    g.fillRect(x - GAP * 0.565, s.top + GAP + 0.5, GAP * 1.13, GAP * 0.5);
  } else if (t === 'half') {
    g.fillRect(x - GAP * 0.565, mid - GAP * 0.5 - 0.5, GAP * 1.13, GAP * 0.5);
  } else if (t === 'quarter') {
    // a stroke a quarter-space thick: the zigzag down to a waist on the middle line, then the
    // hook swinging out right, round the bottom and back up inside
    g.lineWidth = GAP * 0.27; g.lineCap = 'round'; g.lineJoin = 'round';
    g.beginPath();
    g.moveTo(x + GAP * 0.22, mid - GAP * 2.1);
    g.lineTo(x + GAP * 0.94, mid - GAP * 1.1);
    g.lineTo(x + GAP * 0.3, mid + GAP * 0.08);
    g.stroke();
    g.beginPath();
    g.moveTo(x + GAP * 0.3, mid + GAP * 0.08);
    g.bezierCurveTo(x + GAP * 0.8, mid + GAP * 0.3, x + GAP * 0.9, mid + GAP * 1.15, x + GAP * 0.54, mid + GAP * 1.72);
    g.bezierCurveTo(x + GAP * 0.22, mid + GAP * 2.2, x - GAP * 0.26, mid + GAP * 2.0, x - GAP * 0.2, mid + GAP * 1.5);
    g.stroke();
  } else {
    const n = BEAM_LEVELS[t] ?? 1;
    const yTop = mid - (1.1 + Math.floor((n - 1) / 2)) * GAP, yFoot = mid + (n + 0.06) * GAP;
    // the stem's x at height y: it slants from the top right to the foot on the left
    const at = (y: number) => x + GAP * (0.66 - 0.6 * (y - yTop) / (yFoot - yTop));
    g.lineCap = 'butt';
    g.lineWidth = GAP * 0.2;
    g.beginPath(); g.moveTo(at(yTop), yTop); g.lineTo(at(yFoot), yFoot); g.stroke();
    for (let i = 0; i < n; i++) {
      // each hook: a ball left of the stem, its tail running down the stem to a point
      const hy = mid - (0.5 + Math.floor((n - 1) / 2) - i) * GAP, bx = x + GAP * 0.27, rx = GAP * 0.27, ry = GAP * 0.19;
      g.beginPath();
      g.moveTo(bx - rx, hy);
      g.bezierCurveTo(bx - rx, hy - ry * 1.6, bx + rx * 0.3, hy - ry * 1.5, at(hy - GAP * 0.12), hy - GAP * 0.12);
      g.lineTo(at(hy + GAP * 0.5), hy + GAP * 0.5);
      g.lineTo(bx - rx * 0.5, hy + ry * 0.75);
      g.bezierCurveTo(bx - rx * 1.15, hy + ry * 0.5, bx - rx * 1.15, hy + ry * 0.25, bx - rx, hy);
      g.fill();
    }
  }
  // a dotted rest's dots sit right of the glyph, in a space: above the middle line for the
  // quarter-rest family, below the whole/half block that hangs from the second line
  for (let k = 0; k < e.dots; k++) {
    const dy = e.measureRest || t === 'whole' || t === 'half' || t === 'breve' ? GAP * 2.5 : GAP * 1.5;
    g.beginPath();
    g.arc(x + GAP * 1.05 + k * GAP * 0.6, s.top + dy, 1.2, 0, Math.PI * 2);
    g.fill();
  }
}

/** One clef, filled from its traced outline: (x, y) is the glyph box's top-left, `h` its drawn
 *  height. Throws where Path2D cannot take SVG data; the caller falls back to the hand paths. */
function drawClefGlyph(g: CanvasRenderingContext2D, d: string, box: number[], x: number, y: number, h: number, color: string) {
  const p = new Path2D(d);
  const s = h / box[3];
  g.save();
  g.fillStyle = skin(color);
  g.translate(x, y);
  g.scale(s, s);
  g.translate(-box[0], -box[1]);
  g.fill(p);
  g.restore();
}

/** The clefs: the traced engravings where the browser takes SVG paths, otherwise the hand
 *  fallback. The G clef's curl centres on the second line with its tail below the staff; the
 *  F clef's dots straddle the fourth line (from the bottom), the F3 line the geometry reads. */
function drawClef(g: CanvasRenderingContext2D, staff: 1 | 2, x: number, top: number, color: string) {
  try {
    if (staff === 1) drawClefGlyph(g, GCLEF_D, GCLEF_BOX, x + 1, top - GAP * 1.05, GAP * 5.9, color);
    // the traced F clef's dots sit a third of the way into its box: top + 0.15 spaces puts
    // them astride the F line at top + 1 space
    else drawClefGlyph(g, FCLEF_D, FCLEF_BOX, x + 2, top + GAP * 0.15, GAP * 2.9, color);
    return;
  } catch { /* no SVG Path2D here: the hand-drawn clefs below */ }
  g.strokeStyle = skin(color); g.fillStyle = skin(color); g.lineWidth = 1.5; g.lineCap = 'round';
  if (staff === 1) {
    // the G curl sweeps from the top loop down past the G4 line (the 2nd from bottom) to a hook
    const cx = x + 8, yBot = top + STAFF_H + 6;
    g.beginPath();
    g.moveTo(cx + 2, yBot - 4);
    g.bezierCurveTo(cx + 6, yBot + 1, cx - 3, yBot + 2, cx - 2, yBot - 5);
    g.bezierCurveTo(cx - 1, yBot - 11, cx + 5, yBot - 15, cx + 4, yBot - 22);
    g.bezierCurveTo(cx + 3, yBot - 28, cx - 5, yBot - 27, cx - 4, yBot - 21);
    g.bezierCurveTo(cx - 3, yBot - 15, cx + 6, yBot - 12, cx + 3, yBot - 4);
    g.stroke();
    g.beginPath(); g.arc(cx + 4, yBot - 26, 1.3, 0, Math.PI * 2); g.fill();
  } else {
    // the F hook: its head on the F3 line, the bowl swinging below it, the two dots right of it
    const fy = top + GAP;
    g.beginPath();
    g.moveTo(x + 6, fy - GAP * 0.6);
    g.bezierCurveTo(x - 1, fy + GAP * 0.4, x - 1, fy + GAP * 1.5, x + 6, fy + GAP * 2.1);
    g.stroke();
    g.beginPath(); g.arc(x + 6, fy - GAP * 0.6, 1.6, 0, Math.PI * 2); g.fill();
    for (const dy of [-GAP * 0.5, GAP * 0.5]) { g.beginPath(); g.arc(x + 10, fy + dy, 1.3, 0, Math.PI * 2); g.fill(); }
  }
}

/** The grand staff's brace: a shallow S joining the two staves. */
function drawBrace(g: CanvasRenderingContext2D, x: number, top: number, bottom: number, color: string) {
  g.strokeStyle = skin(color); g.lineWidth = 1.6; g.beginPath();
  const mid = (top + bottom) / 2;
  g.moveTo(x + 3, top);
  g.bezierCurveTo(x - 2, top + 10, x + 4, mid - 8, x, mid);
  g.bezierCurveTo(x + 4, mid + 8, x - 2, bottom - 10, x + 3, bottom);
  g.stroke();
}

// ---- the painter -----------------------------------------------------------------------------

export interface ScoreOpts {
  layout: 'grand' | 'treble' | 'bass';
  ch: Channel;
  /** The channel's notes with their pattern indices (`chanNotes`): a selected event is found
   *  by pitch and onset — the engine's `noteIx` counts played notes (loops expanded, sorted),
   *  not pattern indices, so it must not meet the selection directly. */
  notes: readonly { n: Note; i: number }[];
  /** The channel's loop length in steps, when one is set: the notation shows its repeats,
   *  and a repeat's head belongs to the stored note it repeats. */
  loop?: number;
  /** Selected notes (indices into the pattern's notes, the roll's own selection). */
  sel: Set<number>;
  /** The pattern's bar in steps: where each measure's barline falls. */
  barSteps: number;
}

/** The pattern note an event notates (see `scoreNoteAt`), over the source-note list projected
 *  once per draw: −1 when the note is gone (an edit raced the notation) — drawn unselected. */
const patternIx = (srcNotes: ScoreOpts['notes'][number]['n'][], o: ScoreOpts, e: NotationEvent) =>
  e.midi == null ? -1 : scoreNoteAt(srcNotes, o.ch.id, o.ch, e.midi, e.onset, o.loop, e.srcStep);

/**
 * Draws the score over `W`×`H`. `G.kw` must be the keyboard column PLUS the header width
 * ([`scoreHeadW`]): the notes' time axis starts after the fixed clef block, so measure 1
 * and the bar ruler's "1" agree. The header is repainted over the scrolled content, notes
 * scroll under it as they do under the keyboard column.
 */
export function drawScore(g: CanvasRenderingContext2D, W: number, H: number, score: NotationScore, G: RollGeo, o: ScoreOpts) {
  const P = rollPalette();
  g.fillStyle = P.white; g.fillRect(0, 0, W, H);
  const plane = scorePlane(H, o.layout, score);
  const ink = theme.light ? T.fg : T.fgHi;
  const line = rgba(ink, theme.light ? 0.6 : 0.55), bar = rgba(ink, theme.light ? 0.38 : 0.34);
  // the source-note projection once per draw; with nothing selected the default colour
  // short-circuits every lookup (a long score redraws this per head and per beam group)
  const srcNotes = o.notes.map(x => x.n);
  const noteColor = (e: NotationEvent) => {
    if (!o.sel.size) return theme.light ? T.fg2 : T.fgHi;
    const i = patternIx(srcNotes, o, e);
    return i >= 0 && o.sel.has(o.notes[i].i) ? o.ch.color : theme.light ? T.fg2 : T.fgHi;
  };

  // scrolled content first: the staff lines, then barlines over them, then the events (notes and rests)
  const top = plane.staves[0].top, bottom = plane.staves[plane.staves.length - 1].top + STAFF_H;
  const m0 = Math.max(0, Math.floor(G.sx / G.pps / o.barSteps) - 1);
  const nm = score.measures.length;
  g.fillStyle = line;
  for (const s of plane.staves) for (let i = 0; i <= 4; i++) g.fillRect(0, Math.round(s.top + i * GAP) + 0.5, W, 1);
  g.fillStyle = bar;
  for (let m = m0; m <= nm; m++) {
    const x = Math.round(rollX(G, m * o.barSteps));
    if (x < G.kw - 1 || x > W) continue;
    g.fillRect(x, top, 1, plane.blockH);
  }
  const heads: { e: NotationEvent; x: number; y: number; d: number }[] = [];
  for (const e of score.events) {
    const x = rollX(G, e.onset);
    // a note joins `heads` on screen or not: a beam is laid out from its whole run, so it
    // keeps its shape as the run scrolls into view
    if (e.rest) {
      // a whole-measure rest sits in the middle of its bar; the others stand at their onset.
      // A sub-smallest rest (the quantization's own residue, below a 32nd) carries timing for
      // the file but nothing a musician reads: left undrawn
      if (e.units < 3) continue;
      const rx = e.measureRest ? rollX(G, e.onset + (score.measures.find(m => m.index === e.measure)?.units ?? 0) / 24) : x;
      if (rx >= G.kw - GAP * 3 && rx <= W + GAP * 3) {
        const s = plane.staves.find(s => s.staff === e.staff);
        if (s) drawRest(g, e, rx + GAP * 0.7, s, noteColor(e));
      }
      continue;
    }
    const { x: hx, y: hy } = scoreHead(G, plane, e);
    // a layout change can outrun the next notation read: an event whose staff the plane does
    // not draw (the old grand score while Treble is chosen) is skipped, not dereferenced
    const s = plane.staves.find(s => s.staff === e.staff);
    if (!s) continue;
    const d = diaOf(e);
    heads.push({ e, x: hx, y: hy, d });
  }
  // Chords: the heads of one voice sounding together share a stem and count as one note of
  // a beam, so a beamed chord pair beams as two and a chord's stem follows its farthest head
  // instead of each head taking its own side of the middle line.
  interface Chord {
    heads: number[];
    staff: 1 | 2; voice: 1 | 2; measure: number;
    onset: number; end: number;
    /** The chord's lowest and highest diatonic position. */
    dLo: number; dHi: number;
    /** Beam levels its shortest head needs: 0 for a quarter or longer. */
    level: number;
    /** The tuplet's notes-played count (3 for a triplet), 0 for a straight chord. */
    tuplet: number;
  }
  const chords: Chord[] = [];
  const tupletOf = (e: NotationEvent) => (e.tuplet ? e.tuplet[0] : 0);
  for (let i = 0; i < heads.length; i++) {
    const h = heads[i];
    const last = chords[chords.length - 1];
    if (last && last.staff === h.e.staff && last.voice === h.e.voice && last.onset === h.e.onset) {
      last.heads.push(i);
      last.end = Math.max(last.end, h.e.onset + h.e.lenSteps);
      last.dLo = Math.min(last.dLo, h.d); last.dHi = Math.max(last.dHi, h.d);
      last.level = Math.max(last.level, BEAM_LEVELS[h.e.noteType] ?? 0);
      last.tuplet = last.tuplet || tupletOf(h.e);
    } else {
      chords.push({ heads: [i], staff: h.e.staff, voice: h.e.voice, measure: h.e.measure, onset: h.e.onset,
        end: h.e.onset + h.e.lenSteps, dLo: h.d, dHi: h.d, level: BEAM_LEVELS[h.e.noteType] ?? 0, tuplet: tupletOf(h.e) });
    }
  }
  const staffOf = (staff: 1 | 2) => plane.staves.find(s => s.staff === staff);
  const midOf = (staff: 1 | 2) => staffOf(staff)?.midD ?? TREBLE_MID;
  /** The y of diatonic position `d` on a chord's staff. */
  const yOf = (c: Chord, d: number) => {
    const s = staffOf(c.staff)!;
    return s.top + STAFF_H - (d - s.bottomD) * (GAP / 2);
  };
  // a chord's stem goes up when its top sits nearer the middle line than its bottom does, and
  // down otherwise (a chord balanced on the line takes down, as engraved)
  const stemUp = (c: Chord) => c.dHi - midOf(c.staff) < midOf(c.staff) - c.dLo;
  const wholeOf = (e: NotationEvent) => e.noteType === 'whole' || e.noteType === 'breve';
  /** Where a chord's stem stands: at its first head's edge on the side it goes (up right, down
   *  left), so it never pokes through the far side of the tilted head. */
  const stemXOf = (c: Chord, up: boolean) => {
    const rx = GAP * (wholeOf(heads[c.heads[0]].e) ? 0.845 : 0.59);
    return Math.round(heads[c.heads[0]].x + (up ? rx - 0.5 : -rx + 0.5));
  };

  // Stems run 3.5 spaces from the head and are 1 px (an eighth of a space); beams are 0.5
  // thick, each further level 0.75 beyond the one before.
  const STEM = GAP * 3.5, STEM_MIN = GAP * 3;
  const BEAM_W = GAP * 0.5, BEAM_STEP = GAP * 0.75;
  /**
   * The beam of a run, as the end point of each stem: one straight line. It takes the slope
   * of the notes, capped — an octave at full slope is a smear, and beams taller than the gap
   * between close notes would land on their neighbours — then slides out to the nearest
   * position that leaves every stem `STEM_MIN` at least, so a note that leaps away from the
   * rest gets the long stem instead of dragging the beam off the group. Of that line, the
   * least-squares one and the flat one, the one whose stems sit nearest their natural length
   * wins.
   */
  const beamTips = (run: Chord[], up: boolean): number[] => {
    const dir = up ? -1 : 1;
    const x = run.map(c => rollX(G, c.onset));
    const far = run.map(c => yOf(c, up ? c.dHi : c.dLo));
    const n = x.length, span = x[n - 1] - x[0];
    let cap = 0;
    for (let i = 1; i < n; i++) cap += Math.min(GAP, 0.6 * (x[i] - x[i - 1]));
    const clamp = (slope: number) => (span > 0 ? Math.max(-cap / span, Math.min(cap / span, slope)) : 0);
    let sx = 0, sy = 0, sxx = 0, sxy = 0;
    for (let i = 0; i < n; i++) { sx += x[i]; sy += far[i]; sxx += x[i] * x[i]; sxy += x[i] * far[i]; }
    const fit = n * sxx - sx * sx > 0 ? (n * sxy - sx * sy) / (n * sxx - sx * sx) : 0;
    let best = far.map(y => y + dir * STEM), bestCost = Infinity;
    for (const slope of [clamp((far[n - 1] - far[0]) / (span || 1)), clamp(fit), 0]) {
      // the line of this slope nearest the notes that still leaves every stem its minimum
      let c0 = dir < 0 ? Infinity : -Infinity;
      for (let i = 0; i < n; i++) {
        const limit = far[i] + dir * STEM_MIN - slope * (x[i] - x[0]);
        c0 = dir < 0 ? Math.min(c0, limit) : Math.max(c0, limit);
      }
      const ys = x.map(xi => c0 + slope * (xi - x[0]));
      let cost = 0;
      for (let i = 0; i < n; i++) {
        // how far this stem sits from its natural length (short ones count triple)
        const off = dir * (ys[i] - far[i]) - STEM;
        cost += off < 0 ? 3 * off * off : off * off;
      }
      if (cost < bestCost) { bestCost = cost; best = ys; }
    }
    return best;
  };

  // beams: a run of eighth-or-shorter chords of one voice, each starting where the previous
  // one ended, shares a beam instead of carrying a flag each. A run stays inside one beat of
  // the meter (a dotted quarter in 6/8 and its kin) and a tuplet beams alone — except that
  // plain eighths beam for as far as they run on inside a bar: all of it in 2/4 and 3/4, two
  // beats (the half-bar) in 4/4. A barline ends a run, as does a rest, a longer note or a gap.
  // the beat of the meter: the denominator's note — three of them long in a compound meter
  // (x/8 with a triple count, so 9/8 beats by the dotted quarter) — never shorter than a
  // quarter, so 5/8 and its kin still pair their eighths
  const beat = Math.max(192 / score.timeDen * (score.timeNum % 3 === 0 && score.timeDen >= 8 ? 3 : 1), 48) / 12;
  // a quarter-note meter whose beats pair off: an even count that is not compound (6/4)
  const pairsBeats = score.timeDen === 4 && score.timeNum % 2 === 0 && score.timeNum % 3 !== 0;
  // how far a run of plain eighths may reach: the whole bar in a meter of up to three beats
  const eighthSpan = score.timeNum <= 3 ? score.timeNum * beat : pairsBeats ? 2 * beat : beat;
  /** Whether every chord of `group` starts inside one span of `span` steps. */
  const inOne = (group: Chord[], span: number) => {
    const b = Math.floor(group[0].onset / span + 1e-3);
    return group.every(c => Math.floor(c.onset / span + 1e-3) === b);
  };
  const fits = (group: Chord[]) =>
    (group.every(c => c.level === 1 && !c.tuplet) && inOne(group, eighthSpan)) || inOne(group, beat);
  const beamGroups: Chord[][] = [];
  const beamOf = new Map<Chord, { up: boolean; y: number; x: number }>();
  {
    const close = (group: Chord[]) => {
      if (group.length < 2) return; // a lone chord keeps its flags
      // the group's stems point away from the bulk of its notes
      let sum = 0, n = 0;
      for (const c of group) for (const i of c.heads) { sum += heads[i].d; n++; }
      const up = sum / n < midOf(group[0].staff);
      const ys = beamTips(group, up);
      group.forEach((c, i) => beamOf.set(c, { up, y: ys[i], x: stemXOf(c, up) }));
      beamGroups.push(group);
    };
    let run: Chord[] = [];
    for (const c of chords) {
      const prev = run[run.length - 1];
      const joins = c.level > 0 && !!prev && prev.staff === c.staff && prev.voice === c.voice && prev.measure === c.measure
        && prev.tuplet === c.tuplet && Math.abs(c.onset - prev.end) < 0.26;
      if (!joins) {
        close(run);
        run = c.level > 0 ? [c] : [];
        continue;
      }
      // the new chord may narrow the span the run may cover (a 16th after eighths): the chords
      // that no longer fit with it close as their own group
      let k = 0;
      while (k < run.length && !fits([...run.slice(k), c])) k++;
      close(run.slice(0, k));
      run = [...run.slice(k), c];
    }
    close(run);
  }

  // heads, then each chord's stem (to its flag, or into the beam), augmentation dots, tuplet
  // numbers and accidentals
  // one head: its ellipse, augmentation dots and accidental — drawn in the scrolled pass,
  // and again over the header for the opening chords the header repaint covered
  const drawHead = (i: number) => {
    const { e, x, y, d } = heads[i];
    const col = noteColor(e), w = wholeOf(e);
    const hrx = GAP * (w ? 0.845 : 0.59);
    // its ledger lines (one short line per line position past the staff, the walk starting
    // at the first real line position outside the staff, so an off-parity B3 draws only the
    // C4 line above it) — drawn here so an opening head's ledgers survive the header too
    const st = staffOf(e.staff);
    if (st && (d < st.bottomD || d > st.bottomD + 8)) {
      g.fillStyle = line;
      if (d < st.bottomD) for (let dd = st.bottomD - 2; dd >= d; dd -= 2) {
        const ly = st.top + STAFF_H - (dd - st.bottomD) * (GAP / 2);
        g.fillRect(x - GAP * 1.15, Math.round(ly) - 0.5, GAP * 2.3, 1);
      } else for (let dd = st.bottomD + 10; dd <= d; dd += 2) {
        const ly = st.top + STAFF_H - (dd - st.bottomD) * (GAP / 2);
        g.fillRect(x - GAP * 1.15, Math.round(ly) - 0.5, GAP * 2.3, 1);
      }
    }
    g.fillStyle = col; g.strokeStyle = col; g.lineWidth = 1.2;
    g.beginPath();
    g.ellipse(x, y, hrx, GAP * 0.5, -0.32, 0, Math.PI * 2);
    if (w || e.noteType === 'half') g.stroke(); else g.fill();
    for (let k = 0; k < e.dots; k++) {
      // a dot sits in a space: on a line note it steps up into the one above
      const onLine = (d - staffOf(e.staff)!.bottomD) % 2 === 0;
      g.beginPath(); g.arc(x + hrx + GAP * 0.55 + k * GAP * 0.6, y + (onLine ? -GAP / 2 : 0), 1.2, 0, Math.PI * 2); g.fill();
    }
    if (e.accidental) drawAccidental(g, e.accidental, x - hrx - GAP * 1.1, y, col);
  };
  const opening: typeof chords = [];
  for (let ci = 0; ci < chords.length; ci++) {
    const c = chords[ci], first = heads[c.heads[0]];
    if (first.x < G.kw - GAP * 3 || first.x > W + GAP * 3) continue;
    // a head at the music's opening sits on the header's ground: at rest its left half and
    // its accidental are painted over with the header, so the chord is drawn again on top
    // of it — only while the music has not scrolled, when it passes under like the rest
    if (G.sx < 0.5 && c.onset < 0.26) opening.push(c);
    const bm = beamOf.get(c), up = bm ? bm.up : stemUp(c);
    // only a chord of whole notes goes stemless; one stemmed member keeps its stem
    const whole = c.heads.every(i => wholeOf(heads[i].e));
    for (const i of c.heads) drawHead(i);
    // the stem crosses every head: it starts at the outer head on the far side of the beam
    const nearY = yOf(c, up ? c.dLo : c.dHi);
    const farY = yOf(c, up ? c.dHi : c.dLo);
    const tipY = bm ? bm.y : farY + (up ? -1 : 1) * STEM;
    if (!whole) {
      const col = noteColor(first.e);
      // the stem leaves the head's edge just off its centre line, so it never pokes through
      // the far side of the tilted ellipse: up on the right, down on the left
      const stemX = stemXOf(c, up);
      const from = nearY + (up ? -1 : 1) * GAP * 0.17;
      g.fillStyle = col;
      g.fillRect(stemX, Math.min(from, tipY), 1, Math.abs(tipY - from));
      if (!bm) for (let k = 0; k < c.level; k++) drawFlag(g, stemX + 0.5, Math.round(tipY), up, k, col);
    }
    // a tuplet's number once, at the head of its run: 3 for a triplet, 5 for a quintuplet
    const prev = chords[ci - 1];
    const leads = !prev || !prev.tuplet || prev.tuplet !== c.tuplet || prev.staff !== c.staff || prev.voice !== c.voice
      || prev.measure !== c.measure || Math.abs(c.onset - prev.end) >= 0.26;
    if (c.tuplet && leads) {
      g.font = font('italic 600 11px');
      g.fillStyle = rgba(ink, 0.85);
      g.fillText(String(c.tuplet), first.x + (up ? GAP * 0.9 : -GAP * 1.2), tipY + (up ? -GAP * 0.6 : GAP * 1.4));
    }
  }
  // the beams themselves: a quad along the stems' end points, a stroke per level two
  // neighbouring chords share, and a short stub where a chord's extra level finds no
  // neighbour to continue to (the 16th of a dotted-eighth pair)
  for (let gi = 0; gi < beamGroups.length; gi++) {
    const run = beamGroups[gi];
    const dir = beamOf.get(run[0])!.up ? -1 : 1;
    const tips = run.map(c => ({ x: beamOf.get(c)!.x, y: beamOf.get(c)!.y }));
    const slope = (tips[run.length - 1].y - tips[0].y) / (tips[run.length - 1].x - tips[0].x || 1);
    const col = (k: number) => noteColor(heads[run[k].heads[0]].e);
    const quad = (a: { x: number; y: number }, b: { x: number; y: number }, off: number, color: string) => {
      g.fillStyle = skin(color);
      g.beginPath();
      g.moveTo(a.x, a.y + off); g.lineTo(b.x, b.y + off);
      g.lineTo(b.x, b.y + off + dir * BEAM_W); g.lineTo(a.x, a.y + off + dir * BEAM_W);
      g.closePath(); g.fill();
    };
    quad(tips[0], tips[tips.length - 1], 0, col(0));
    for (let k = 0; k < tips.length; k++) {
      const thruL = k > 0 ? Math.min(run[k - 1].level, run[k].level) : 0;
      const thruR = k < run.length - 1 ? Math.min(run[k].level, run[k + 1].level) : 0;
      for (let L = 1; L < run[k].level; L++) {
        const off = dir * L * BEAM_STEP;
        if (L < thruL) quad(tips[k - 1], tips[k], off, col(k));
        else if (L >= thruR) {
          // continued by neither side: a stub, pointing back into the group
          const to = k > 0 ? -1 : 1, len = Math.min(GAP * 1.5, Math.abs(tips[k + to].x - tips[k].x) * 0.5);
          quad(tips[k], { x: tips[k].x + to * len, y: tips[k].y + to * len * slope }, off, col(k));
        }
      }
    }
  }
  // ties: an arc from each chain's first piece to the piece that stops it (same note, same staff)
  const first: Map<number, { x: number; y: number; staff: 1 | 2; d: number }> = new Map();
  for (const h of heads) {
    if (h.e.noteIx == null) continue;
    if (h.e.tieStop && first.has(h.e.noteIx)) {
      const a = first.get(h.e.noteIx)!;
      if (a.staff === h.e.staff && h.x > a.x) {
        const up = a.d < (plane.staves.find(s => s.staff === a.staff)?.midD ?? TREBLE_MID);
        const dir = up ? -1 : 1;
        g.strokeStyle = rgba(theme.light ? T.fg : T.fgHi, 0.8); g.lineWidth = 1.2;
        g.beginPath();
        g.moveTo(a.x + GAP * 0.9, a.y + dir * GAP * 0.8);
        g.quadraticCurveTo((a.x + h.x) / 2, a.y + dir * GAP * 2.4, h.x - GAP * 0.9, h.y + dir * GAP * 0.8);
        g.stroke();
      }
    }
    // every piece advances the chain's start, so a three-piece tie draws 12→16 then 16→32
    first.set(h.e.noteIx, { x: h.x, y: h.y, staff: h.e.staff, d: h.d });
  }

  // the fixed header: painted over the scrolled content, then the glyphs on redrawn staff lines
  const kw = G.kw;
  g.fillStyle = P.white; g.fillRect(0, 0, kw, H);
  g.fillStyle = line;
  for (const s of plane.staves) for (let i = 0; i <= 4; i++) g.fillRect(2, Math.round(s.top + i * GAP) + 0.5, kw - 2, 1);
  g.fillRect(Math.round(kw - 1.5), top, 1, plane.blockH); // the header's own opening barline
  const inkHead = rgba(ink, theme.light ? 0.85 : 0.8);
  if (plane.staves.length === 2) drawBrace(g, 5, top, bottom, inkHead);
  for (const s of plane.staves) drawClef(g, s.staff, 11, s.top, inkHead);
  // key signature: the sharp/flat order, an octave lower on the bass staff (treble d − 14)
  if (score.fifths) {
    const SHARP_D = [38, 35, 39, 36, 33, 37, 34], FLAT_D = [34, 37, 33, 36, 32, 35, 30];
    const order = score.fifths > 0 ? SHARP_D : FLAT_D;
    const kind = score.fifths > 0 ? 'sharp' : 'flat';
    for (const s of plane.staves) {
      const glyph: NonNullable<NotationEvent['accidental']> = kind;
      for (let i = 0; i < Math.min(Math.abs(score.fifths), 7); i++) {
        const d = order[i] + (s.staff === 2 ? -14 : 0);
        const y = s.top + STAFF_H - (d - s.bottomD) * (GAP / 2);
        drawAccidental(g, glyph, 32 + i * KS_W, y, inkHead);
      }
    }
  }
  // time signature: the two numbers stacked over the staff's halves, a slot left of them
  // for the first notehead's accidental
  const tsX = kw - 16 - GAP * 2;
  g.font = font('600 13px');
  g.fillStyle = inkHead; g.textAlign = 'center';
  for (const s of plane.staves) {
    g.fillText(String(score.timeNum), tsX, s.top + GAP * 1.9);
    g.fillText(String(score.timeDen), tsX, s.top + GAP * 3.6);
  }
  g.textAlign = 'left';
  // the opening chords once more, on top of the header: the repaint covers everything left
  // of the music origin, and the first notehead's left half and accidental live there
  for (const c of opening) for (const i of c.heads) drawHead(i);
}
