// The shared visualisation kit: which frames get through the telemetry gate, the analyser
// tilt law, the log frequency axis with its major lines, and the spectrum/scope path builders.
import { beforeAll, describe, expect, it } from 'vitest';
import { BAND_F, TeleGate, bandColor, freqGrid, isSilent, scope, specCurve, specPath, specTilt } from './common';
import { patchCanvasRecording, texts, type RecCtx } from '../../test/canvasRecorder';

beforeAll(() => {
  patchCanvasRecording();
  (globalThis as Record<string, unknown>).Path2D ??= class {
    moveTo() {} lineTo() {} rect() {} arc() {} closePath() {} bezierCurveTo() {} quadraticCurveTo() {} addPath() {}
  };
});

const ctx = (): RecCtx => patchCanvasRecording();

describe('TeleGate (the redraw gate)', () => {
  const frame = (seq: number, inPeak = 0.5, outPeak = 0.4) =>
    ({ seq, inPeak, outPeak, meters: new Float32Array(4) }) as never;
  it('lets a new telemetry seq through, blocks a repeated one, and nothing at all on null', () => {
    const g = new TeleGate();
    expect(g.fresh(null)).toBe(false);
    const a = frame(1);
    expect(g.fresh(a)).toBe(true);
    expect(g.fresh(a)).toBe(false);
    expect(g.fresh(frame(2))).toBe(true);
  });
  it('keeps drawing a couple of silent frames after sound, then parks', () => {
    const g = new TeleGate();
    expect(g.fresh(frame(1))).toBe(true);
    // the tail is still ringing: `keep` silent frames pass
    expect(g.fresh(frame(2, 0, 0))).toBe(true);
    expect(g.fresh(frame(3, 0, 0))).toBe(true);
    expect(g.fresh(frame(4, 0, 0))).toBe(false);
    expect(g.fresh(frame(5, 0, 0))).toBe(false);
  });
  it('a longer keep draws longer, and any sound resets the silent run', () => {
    const g = new TeleGate();
    expect(g.fresh(frame(1), 4)).toBe(true);
    for (let s = 2; s <= 5; s++) expect(g.fresh(frame(s, 0, 0), 4)).toBe(true);
    expect(g.fresh(frame(6, 0, 0), 4)).toBe(false);
    // sound again: the run restarts
    expect(g.fresh(frame(7))).toBe(true);
    expect(g.fresh(frame(8, 0, 0))).toBe(true);
  });
  it('remembers the seq it saw last', () => {
    const g = new TeleGate();
    expect(g.last).toBe(-1);
    g.fresh(frame(41));
    g.fresh(frame(42));
    expect(g.last).toBe(42);
  });
});

describe('isSilent', () => {
  it('treats digital silence as silence, the 1e-5 peak itself as sound', () => {
    expect(isSilent(null)).toBe(true);
    expect(isSilent({ inPeak: 0, outPeak: 0 } as never)).toBe(true);
    expect(isSilent({ inPeak: 9e-6, outPeak: 9e-6 } as never)).toBe(true);
    expect(isSilent({ inPeak: 1e-5, outPeak: 0 } as never)).toBe(false);
    expect(isSilent({ inPeak: 0, outPeak: 1e-5 } as never)).toBe(false);
    expect(isSilent({ inPeak: 0, outPeak: 0.4 } as never)).toBe(false);
  });
});

describe('the analyser tilt', () => {
  it('is flat at 1 kHz, falls to the left, rises to the right (4.5 dB/oct)', () => {
    const k1k = BAND_F.findIndex(f => f >= 1000);
    expect(specTilt(k1k)).toBeCloseTo(0, 1);
    expect(specTilt(0)).toBeCloseTo(4.5 * Math.log2(20 / 1000), 6);
    expect(specTilt(127)).toBeCloseTo(4.5 * Math.log2(20000 / 1000), 6);
    expect(specTilt(k1k - 1)).toBeLessThan(0);
    expect(specTilt(k1k + 1)).toBeGreaterThan(0);
  });
  it('hands out cycling band colours that never hit the undefined end', () => {
    expect(bandColor(0)).toBe(bandColor(5));
    expect(bandColor(23)).toBe(bandColor(28));
    expect(bandColor(3)).toBeTruthy();
  });
});

describe('specCurve', () => {
  it('runs left to right through quadratic midpoints, closed down at the floor', () => {
    const g = ctx();
    const spec = new Float32Array(4);
    specCurve(g, spec, 100, db => db, 50);
    const quads = g.calls.filter(([n]) => n === 'quadraticCurveTo');
    expect(quads.length).toBe(3); // one midpoint arc per pair of bands
    const lines = g.calls.filter(([n]) => n === 'lineTo').map(([, a]) => a as number[]);
    expect(lines[0]).toEqual([0, specTilt(0)]); // starts at the left edge, tilted first band
    // the last band lands on its own value before the floor corners close the shape
    expect(lines[1]).toEqual([100, specTilt(3)]);
    expect(lines[2]).toEqual([100, 50]); // down to the floor at the right edge
    expect(g.calls.some(([n]) => n === 'closePath')).toBe(true);
  });
});

describe('specPath', () => {
  it('fills and strokes on the −96..0 dB scale, or strokes alone', () => {
    const g = ctx();
    specPath(g, new Float32Array(8).fill(-48), 200, 60, '#123', '#456');
    expect(g.calls.filter(([n]) => n === 'fill').length).toBe(1);
    expect(g.calls.filter(([n]) => n === 'stroke').length).toBe(1);
    // half scale (−48 dB on −96..0) puts the curve mid-height: the first band sits tilted −20.7 → 0.77·60 ≈ 46
    const [, firstArgs] = g.calls.filter(([n]) => n === 'lineTo')[0];
    const [, firstY] = firstArgs as number[];
    expect(firstY).toBeGreaterThan(40);
    expect(firstY).toBeLessThan(52);
    const g2 = ctx();
    specPath(g2, new Float32Array(8), 200, 60, null, '#456');
    expect(g2.calls.some(([n]) => n === 'fill')).toBe(false);
    expect(g2.calls.some(([n]) => n === 'stroke')).toBe(true);
  });
});

describe('scope', () => {
  it('draws half the samples from the first upward zero crossing', () => {
    const g = ctx();
    const td = new Float32Array(256);
    for (let i = 0; i < 256; i++) td[i] = Math.sin(2 * Math.PI * i / 64); // 4 cycles
    scope(g, td, 5, 5, 100, 40, '#abc');
    const lines = g.calls.filter(([n]) => n === 'lineTo').length;
    expect(lines).toBe(127); // m = n − half → 128 points → 127 segments
    expect(g.calls.some(([n]) => n === 'moveTo')).toBe(true);
    expect(g.calls.some(([n]) => n === 'stroke')).toBe(true);
  });
  it('stays on the midline for silence, and never throws on flat data', () => {
    const g = ctx();
    scope(g, new Float32Array(256), 0, 0, 100, 40, '#abc');
    const lines = g.calls.filter(([n]) => n === 'lineTo').map(([, a]) => a as number[]);
    // every point clamps to 0 → the midline of the 40 px window
    for (const [, y] of lines) expect(y).toBeCloseTo(20, 5);
  });
});

describe('freqGrid', () => {
  it('labels 30 Hz … 10k and skips the 20 k label', () => {
    const g = ctx();
    freqGrid(g, 600, 200);
    expect(texts(g)).toEqual(['30', '50', '100', '200', '300', '500', '1k', '2k', '3k', '5k', '10k']);
    // twelve grid lines, the three decades drawn brighter
    expect(g.calls.filter(([n]) => n === 'moveTo').length).toBe(12);
    const major = g.calls.filter(([n, a]) => n === 'stroke' && a.length === 0);
    expect(major.length).toBe(12);
  });
  it('draws the first line at the 30 Hz position of the log axis', () => {
    const g = ctx();
    freqGrid(g, 600, 200, 10);
    const [, firstArgs] = g.calls.filter(([n]) => n === 'moveTo')[0];
    const [firstX] = firstArgs as number[];
    expect(firstX).toBe(Math.round(10 + Math.log(30 / 20) / Math.log(1000) * 600) + 0.5);
  });
});
