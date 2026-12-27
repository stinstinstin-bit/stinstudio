// The Warp visualisation: which frames get through the redraw gate, which slot the strip shows
// as playing / queued (live meter vs the parameter fallback), the hover speed readout, the
// "not heard yet" shading while the buffer fills, and the hold banner.
import { beforeAll, describe, expect, it } from 'vitest';
import { flush } from 'solid-js';
import type { FxFrame } from '../../api/telemetry';
import type { AutoPoint, Fx } from '../../api/types';
import { BAR, DEPTH, slotKey, speedAt, speedText } from '../../lib/warp';
import { t } from '../../lib/i18n';
import { patchCanvasRecording, texts } from '../../test/canvasRecorder';
import { WarpViz } from './warp';

beforeAll(() => {
  patchCanvasRecording();
  (globalThis as Record<string, unknown>).Path2D ??= class {
    moveTo() {} lineTo() {} rect() {} arc() {} closePath() {} bezierCurveTo() {} quadraticCurveTo() {} addPath() {}
  };
});

const pts = (ps: [number, number][]): AutoPoint[] => ps.map(([t, v]) => ({ t, v }));
const maps = (time: AutoPoint[][]) =>
  ({ time: time.map((points, i) => ({ name: 'Map ' + i, points })), vol: Array.from({ length: 16 }, (_, i) => ({ name: 'v' + i, points: [{ t: 0, v: 1 }, { t: BAR, v: 1 }] })) });
const fx = (opts: { bypass?: boolean; params?: Record<string, number>; time?: AutoPoint[][] } = {}): Fx =>
  ({ type: 'warp', bypass: opts.bypass ?? false, params: opts.params ?? {}, maps: maps(opts.time ?? [pts([[0, 1], [BAR, 1]])]), name: 'Warp' } as unknown as Fx);

const frame = (seq: number, meters: Float32Array = new Float32Array(12), loud = true): FxFrame => ({
  id: 1,
  inPeak: loud ? 0.5 : 0,
  outPeak: loud ? 0.4 : 0,
  grDb: 0,
  meters,
  specIn: new Float32Array(128),
  specOut: new Float32Array(128),
  scopeIn: new Float32Array(256),
  scopeOut: new Float32Array(256),
  xy: new Float32Array(2048),
  xyN: 0,
  seq,
  at: 0,
});

const draw = (f: Fx, meters?: Float32Array, dress?: (v: WarpViz) => void) => {
  const v = new WarpViz();
  v.update(f, meters ? frame(1, meters) : frame(1));
  dress?.(v);
  const ctx = patchCanvasRecording(); // fresh recording per draw, so texts are this picture only
  const g = document.createElement('canvas').getContext('2d') as CanvasRenderingContext2D;
  v.draw(g, 600, 240, f);
  return ctx;
};

describe('WarpViz.update (the redraw gate)', () => {
  it('wants one picture when created, then follows the telemetry seq and ignores repeats', () => {
    const v = new WarpViz();
    const f = fx();
    expect(v.update(f, null)).toBe(true); // first draw after mount
    expect(v.update(f, null)).toBe(false);
    const a = frame(1);
    expect(v.update(f, a)).toBe(true);
    expect(v.update(f, a)).toBe(false);
  });
  it('redraws when a meter actually moves, stays quiet when the numbers are the same', () => {
    const v = new WarpViz();
    const f = fx();
    v.update(f, frame(1, new Float32Array(12)));
    expect(v.update(f, frame(2, new Float32Array(12)))).toBe(false); // same numbers, new seq
    const m = new Float32Array(12);
    m[1] = 3; // the time slot that plays moved
    expect(v.update(f, frame(3, m))).toBe(true);
  });
  it('clears the playhead markers when telemetry stops', () => {
    const v = new WarpViz();
    const f = fx();
    const m = new Float32Array(12);
    m[0] = 1.5; // playhead inside the bar
    v.update(f, frame(1, m));
    expect(v.update(f, null)).toBe(true); // a last picture without the playhead
    const mm = (v as unknown as { m: Float32Array }).m;
    expect(mm[0]).toBe(-1);
    expect(v.update(f, null)).toBe(false);
  });
});

describe('WarpViz slot tracking', () => {
  it('reads the playing and queued slots from the live meters', () => {
    const v = new WarpViz();
    const m = new Float32Array(12);
    m[0] = 1; // playing
    m[1] = 5; m[2] = 9.4; m[3] = 7.6;
    v.update(fx(), frame(1, m));
    expect(v.playing(fx(), 'time')).toBe(5);
    expect(v.playing(fx(), 'vol')).toBe(9);
    expect(v.queued('time')).toBe(8);
    expect(v.queued('vol')).toBe(0); // meter 4 is quiet
  });
  it('falls back to the slot parameters while no telemetry has arrived', () => {
    const v = new WarpViz();
    const f = fx({ params: { tslot: 3, vslot: 11 } });
    expect(v.playing(f, 'time')).toBe(3);
    expect(v.playing(f, 'vol')).toBe(11);
    expect(v.queued('time')).toBe(-1);
  });
});

describe('map speed helpers (lib/warp)', () => {
  it('a flat map plays at normal speed, a falling one reverses, the bottom is stopped', () => {
    expect(speedAt(pts([[0, 1], [BAR, 1]]), 2)).toBeCloseTo(1);
    expect(speedText(speedAt(pts([[0, 1], [BAR, 1]]), 2))).toBe('×1.00');
    // v drops 0.5 over one beat: slope × DEPTH = −4, so the tape runs backwards at 3×
    expect(speedAt(pts([[0, 1], [1, 0.5], [BAR, 0.5]]), 0.5)).toBeCloseTo(-3);
    expect(speedText(-3)).toContain('reverse');
    expect(speedText(0)).toBe(t('c.fx.warp.stop'));
  });
});

describe('WarpViz.draw', () => {
  it('names the edited slot (number, name) with its state', () => {
    const out = texts(draw(fx()));
    expect(out.some(s => s.startsWith('1 · Map 0 · '))).toBe(true);
    // the zeroed meters say slot 0 is the one playing (and running), so it reads "playing"
    expect(out.some(s => s.endsWith(t('c.fx.warp.playing')))).toBe(true);
    expect(out.some(s => s.endsWith(t('c.fx.warp.editing')))).toBe(false);
  });
  it('shows the speed under the pointer on the time bank only when a map exists', () => {
    const pts2 = pts([[0, 1], [BAR, 0.5]]);
    const out = texts(draw(fx({ time: [pts2] }), undefined, v => { v.hoverX = 2; }));
    expect(out).toContain(speedText(speedAt(pts2, 2)));
  });
  it('shades what the buffer does not hold yet, and says nothing once it does', () => {
    const filling = new Float32Array(12);
    filling[0] = 1; filling[10] = 0; // playing, no seconds of audio seen yet
    expect(texts(draw(fx(), filling))).toContain(t('c.fx.warp.notBuffered'));
    const full = new Float32Array(12);
    full[0] = 1; full[10] = 120; // two minutes heard: far more than the 8-beat depth
    expect(texts(draw(fx(), full))).not.toContain(t('c.fx.warp.notBuffered'));
  });
  it('raises the hold banner while a hold records or loops the bar', () => {
    const rec = new Float32Array(12);
    rec[0] = 1; rec[9] = 1;
    expect(texts(draw(fx(), rec))).toContain(t('c.fx.warp.holdRecording'));
    const loop = new Float32Array(12);
    loop[0] = 1; loop[9] = 2;
    expect(texts(draw(fx(), loop))).toContain(t('c.fx.warp.holdLooping'));
    expect(texts(draw(fx()))).not.toContain(t('c.fx.warp.holdRecording'));
  });
  it('survives a missing map, a deleted map and extreme depths', () => {
    expect(() => texts(draw(fx({ time: [[]] })))).not.toThrow(); // a slot with no points yet
    // no maps at all on the fx
    const bare = { type: 'warp', bypass: false, params: {}, name: 'Warp' } as unknown as Fx;
    expect(() => texts(draw(bare))).not.toThrow();
    // the edited slot points past the maps (deleted elsewhere): nothing to draw, no throw
    expect(() => texts(draw(fx(), undefined, v => { v.edit.time = 15; v.edit.vol = 15; }))).not.toThrow();
    // extreme depths: the curve maths must stay sane at the rails
    expect(() => texts(draw(fx({ time: [pts([[0, 1e9], [BAR, -1e9]])] })))).not.toThrow();
  });
  it('the grid depth stays inside what the time axis spans', () => {
    // the y axis runs 0..1 = DEPTH beats back over one BAR; the maths the guides draw on
    expect(DEPTH / BAR).toBe(2); // the reverse guides' slope
  });
});

describe('MIDI keys and slot names', () => {
  it('32 keys from First key: the time slots, then the volume slots; none with keys off', () => {
    expect(slotKey({ keys: 1, keylo: 3 }, 'time', 0)).toBe('C2');
    expect(slotKey({ keys: 2, keylo: 3 }, 'vol', 2)).toBe('F#3');
    expect(slotKey({ keys: 2 }, 'time', 15)).toBe('D#3');
    expect(slotKey({ keylo: 3 }, 'time', 0)).toBe('');
  });
  it('the header shows the edited slot\'s key and can be pressed to rename it', () => {
    const f = fx({ params: { keys: 1, keylo: 4 } });
    expect(texts(draw(f)).some(s => s.startsWith('1 · Map 0 · C3 · '))).toBe(true);
    expect(new WarpViz().hit(f, 60, 106, 600, 300)).toEqual({ kind: 'name' });
  });
});

describe('WarpViz editor state', () => {
  it('set() switches bank, tool, grid and the edited slot, and bumps the toolbar revision', () => {
    const v = new WarpViz();
    const r0 = v.rev();
    v.set({ bank: 'vol', tool: 'draw', grid: 0.5, slot: 3 });
    flush();
    expect([v.bank, v.tool, v.grid, v.edit.vol, v.edit.time]).toEqual(['vol', 'draw', 0.5, 3, 0]);
    expect(v.rev()).toBe(r0 + 1);
    v.set({ shape: 'fadeIn' }); // the shape belongs to the edited bank
    expect(v.shape).toEqual({ time: 'free', vol: 'fadeIn' });
  });
  it('Draw and Erase hit the plot as a whole (no point dragging), the strip hits slots', () => {
    const v = new WarpViz(), f = fx({ time: [pts([[0, 1], [2, 0.5], [BAR, 1]])] });
    v.set({ tool: 'draw' });
    expect(v.hit(f, 300, 150, 600, 300)).toEqual({ kind: 'plot' });
    // two rows of eight
    expect(v.hit(f, 8 + 73 * 2 + 10, 20, 600, 300)).toEqual({ kind: 'slot', k: 2 });
    expect(v.hit(f, 8 + 73 * 2 + 10, 70, 600, 300)).toEqual({ kind: 'slot', k: 10 });
  });
  it('draws the input level only from frames it was fed, under any tool', () => {
    const v = new WarpViz();
    const m = new Float32Array(12);
    m[0] = 1;
    v.ingest(frame(1, m));
    m[0] = 1.2;
    v.ingest(frame(2, m));
    const wave = (v as unknown as { wave: Float32Array }).wave;
    // bins 32..38 (beats 1.0..1.2 of 4 over 128 bins) took the level, the rest stayed silent
    expect(wave[32]).toBeCloseTo(0.5);
    expect(wave[38]).toBeCloseTo(0.5);
    expect(wave[60]).toBe(0);
  });
});
