// The de-esser window: the split geometry, which frames keep the history scrolling, what the
// meters hold, and the picture a user sees (threshold chip, legend, detector band, listen note).
import { beforeAll, describe, expect, it } from 'vitest';
import type { FxFrame } from '../../api/telemetry';
import type { Fx } from '../../api/types';
import { hzText } from '../../lib/format';
import { t as tr } from '../../lib/i18n';
import { patchCanvasRecording, texts } from '../../test/canvasRecorder';
import { DeessViz, deessDb, deessFx, deessGeom, deessXf, deessY } from './deess';

beforeAll(() => {
  patchCanvasRecording();
  (globalThis as Record<string, unknown>).Path2D ??= class {
    moveTo() {} lineTo() {} rect() {} arc() {} closePath() {} bezierCurveTo() {} quadraticCurveTo() {} addPath() {} roundRect() {}
  };
});

const fx = (bypass = false, params: Record<string, number> = {}): Fx =>
  ({ type: 'deess', bypass, params, name: 'De-esser' } as unknown as Fx);

const frame = (seq: number, meters: Float32Array = new Float32Array(32), loud = true): FxFrame => ({
  id: 1, inPeak: loud ? 0.5 : 0, outPeak: loud ? 0.4 : 0, grDb: 0, meters,
  specIn: new Float32Array(128), specOut: new Float32Array(128),
  scopeIn: new Float32Array(256), scopeOut: new Float32Array(256),
  xy: new Float32Array(2048), xyN: 0, seq, at: 0,
});

const deessMeters = (gr = -3, side = 0.5) => {
  const m = new Float32Array(32); m[0] = gr; m[1] = -9; m[2] = side; return m;
};

const draw = (params: Record<string, number> = {}, meters = new Float32Array(32), loud = true, bypass = false) => {
  const v = new DeessViz();
  v.update(fx(bypass, params), frame(1, meters, loud), 1000);
  const ctx = patchCanvasRecording(); // fresh recording per draw, so texts are this picture only
  const g = document.createElement('canvas').getContext('2d') as CanvasRenderingContext2D;
  v.draw(g, 600, 240, fx(bypass, params), null, { selBand: null, fxId: 1, now: 1000 });
  return ctx;
};

describe('de-esser geometry', () => {
  it('splits the canvas into history and analyser, clamped side pane', () => {
    const G = deessGeom(1000, 240);
    expect(G.sx).toBe(1000 - G.sw);
    expect(G.hw).toBe(1000 - G.sw - 1);
    expect(G.sw).toBe(Math.round(Math.min(Math.max(1000 * 0.34, 180), 260)));
    const narrow = deessGeom(400, 240);
    expect(narrow.sw).toBe(180); // never narrower than 180 px
  });
  it('maps dB to pixels and back: 0 dB at the top, −66 at the bottom', () => {
    expect(deessY(0, 240)).toBe(deessGeom(1000, 240).top);
    expect(deessY(-66, 240)).toBe(deessGeom(1000, 240).bot);
    expect(deessDb(deessY(-33, 240), 240)).toBeCloseTo(-33, 5);
    expect(deessDb(deessY(-90, 240), 240)).toBeCloseTo(-66, 5); // below the floor clamps
  });
  it('maps analyser x to frequency and back', () => {
    const f = 6000;
    expect(deessXf(deessFx(f, 1000, 240), 1000, 240)).toBeCloseTo(f, 3);
    expect(deessXf(0, 1000, 240)).toBe(20); // clamped to the left edge of the plot
  });
});

describe('DeessViz.update', () => {
  it('moves on a loud frame and keeps moving while the smoothed spectrum settles', () => {
    const v = new DeessViz();
    expect(v.update(fx(), frame(1, deessMeters()), 0)).toBe(true);
    expect(v.update(fx(), frame(1, deessMeters()), 16)).toBe(true);
  });
  it('parks once the sound stops and the smoothed spectrum has emptied', () => {
    const v = new DeessViz();
    let now = 0;
    for (let i = 0; i < 20; i++) { v.update(fx(), frame(1, deessMeters()), now); now += 16; }
    let live = true, steps = 0;
    while (live && steps++ < 300) { now += 50; live = v.update(fx(), frame(steps + 1, deessMeters(), false), now); }
    expect(live).toBe(false);
    expect(now).toBeGreaterThan(1000); // it did not stop on a dime
    expect(now).toBeLessThan(20000); // but parked eventually
  });
  it('holds the sidechain level and gain reduction, zeroing both on silence', () => {
    const v = new DeessViz();
    v.update(fx(), frame(1, deessMeters(-3, 0.5)), 0);
    const s = v as unknown as { sibNow: number; grNow: number };
    expect(s.sibNow).toBe(0.5);
    expect(s.grNow).toBe(-3);
    v.update(fx(), frame(2, deessMeters(), false), 100);
    expect(s.sibNow).toBe(0);
    expect(s.grNow).toBe(0);
  });
});

describe('DeessViz.draw', () => {
  it('draws the dB grid, the four-entry legend and the threshold chip', () => {
    const t = texts(draw());
    for (const d of ['-12', '-24', '-36', '-48', '-60']) expect(t).toContain(d);
    expect(t).toContain(tr('c.viz.input'));
    expect(t).toContain(tr('c.viz.output'));
    expect(t).toContain(tr('c.viz.detector'));
    expect(t).toContain(tr('c.viz.reduction'));
    expect(t.some(s => s.startsWith('THR '))).toBe(true);
    expect(t).toContain('THR -32 dB'); // the default threshold
    expect(t).toContain('Sibilance');
    expect(t).toContain('0.0 dB'); // no reduction at the defaults
  });
  it('reads the live gain reduction in red-number territory and the detector handle frequency', () => {
    const t = texts(draw({}, deessMeters(-6)));
    expect(t.some(s => /^−\d+\.\d dB$/.test(s))).toBe(true); // a signed reduction readout
    expect(t).toContain(hzText(6000)); // the detector band handle
    for (const f of ['100', '1k', '10k']) expect(t).toContain(f);
  });
  it('tells you the side-chain is being soloed when listen is on, not otherwise', () => {
    expect(texts(draw({ listen: 1 }))).toContain(tr('c.viz.listenS'));
    expect(texts(draw({}))).not.toContain(tr('c.viz.listenS'));
  });
  it('survives an all-zero frame and extreme parameters', () => {
    expect(() => texts(draw({ thr: -60, range: 1, freq: 20000 }, new Float32Array(32)))).not.toThrow();
    expect(() => texts(draw({ thr: 0, range: 24, freq: 500 }, new Float32Array(32), false))).not.toThrow();
  });
});
