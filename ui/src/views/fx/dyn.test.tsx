// The compressor window: which frames get through the gate, what the update keeps
// (level, sidechain detection, GR) and the picture (readouts, histories).
import { beforeAll, describe, expect, it } from 'vitest';
import type { FxFrame } from '../../api/telemetry';
import type { Fx } from '../../api/types';
import { patchCanvasRecording, texts } from '../../test/canvasRecorder';
import { COMP_FLOOR, DynViz } from './dyn';
import { onWaveLine, waveDrag, waveGeom, waveY } from './wave';

beforeAll(() => {
  patchCanvasRecording();
  (globalThis as Record<string, unknown>).Path2D ??= class {
    moveTo() {} lineTo() {} rect() {} arc() {} closePath() {} bezierCurveTo() {} quadraticCurveTo() {} addPath() {} roundRect() {}
  };
});

// valid compressor defaults, each test overrides only what it cares about
const fx = (type = 'comp', params: Record<string, number> = {}, key: number | null = null, bypass = false): Fx =>
  ({ type, bypass, params: { thr: -24, ratio: 4, gain: 0, ...params }, key, name: 'Comp' } as unknown as Fx);

const frame = (seq: number, meters: Float32Array, loud = true, inPeak = 0.5, grDb = 0): FxFrame => ({
  id: 1, inPeak: loud ? inPeak : 0, outPeak: loud ? 0.4 : 0, grDb, meters,
  specIn: new Float32Array(128), specOut: new Float32Array(128),
  scopeIn: new Float32Array(256), scopeOut: new Float32Array(256),
  xy: new Float32Array(2048), xyN: 0, seq, at: 0,
});

const compMeters = (det = -10, side = 0) => {
  const m = new Float32Array(4); m[0] = det; m[1] = side; return m;
};

const draw = (f: Fx, meters: Float32Array, loud = true, inPeak = 0.5, grDb = 0) => {
  const v = new DynViz();
  v.update(f, frame(1, meters, loud, inPeak, grDb));
  const ctx = patchCanvasRecording(); // fresh recording per draw, so texts are this picture only
  const g = document.createElement('canvas').getContext('2d') as CanvasRenderingContext2D;
  v.draw(g, 600, 240, f);
  return ctx;
};

describe('DynViz.update (the redraw gate)', () => {
  it('lets a new telemetry seq through, blocks a repeated one, and nothing at all on null', () => {
    const v = new DynViz();
    const a = frame(1, compMeters());
    expect(v.update(fx(), a)).toBe(true);
    expect(v.update(fx(), a)).toBe(false);
    expect(v.update(fx(), null)).toBe(false);
  });
  it('keeps drawing through silence — the level and GR history span the whole window', () => {
    const v = new DynViz();
    expect(v.update(fx(), frame(1, compMeters()))).toBe(true);
    for (let s = 2; s <= 200; s++) expect(v.update(fx(), frame(s, new Float32Array(4), false))).toBe(true);
  });
});

describe('what the update keeps', () => {
  it('reads the input level from the peak, silence as −90 dB', () => {
    const v = new DynViz();
    v.update(fx(), frame(1, new Float32Array(4), true, 0.25));
    const s = v as unknown as { inDb: number; gr: number };
    expect(s.inDb).toBeCloseTo(20 * Math.log10(0.25), 5);
    expect(s.gr).toBe(0);
    v.update(fx(), frame(2, new Float32Array(4), false));
    expect(s.inDb).toBe(-90);
  });
  it('hears the sidechain instead of the input when the detector reports one', () => {
    const v = new DynViz();
    v.update(fx('comp', {}, 7), frame(1, compMeters(-14, 1)));
    const s = v as unknown as { sc: boolean; inDb: number };
    expect(s.sc).toBe(true);
    expect(s.inDb).toBe(-14);
    // no sidechain key: the detector meter is ignored
    const v2 = new DynViz();
    v2.update(fx('comp', {}, null), frame(1, compMeters(-14, 1)));
    expect((v2 as unknown as { sc: boolean }).sc).toBe(false);
  });
  it('keeps the gain reduction from the frame', () => {
    const v = new DynViz();
    v.update(fx(), frame(1, compMeters(), true, 0.5, -4.5));
    expect((v as unknown as { gr: number }).gr).toBe(-4.5);
  });
});

describe('DynViz.draw', () => {
  it('reads GR and the input level, as −∞ when there is no signal', () => {
    const t = texts(draw(fx(), compMeters(-10, 0), true, 0.25, -3.2));
    expect(t).toContain('GR -3.2 dB');
    expect(t).toContain('IN -12.0 dB'); // 20·log10(0.25)
    const quiet = texts(draw(fx(), new Float32Array(4), false));
    expect(quiet).toContain('GR 0.0 dB');
    expect(quiet).toContain('IN -∞ dB');
  });
  it('labels the sidechain readout SC when the detector is on it', () => {
    const t = texts(draw(fx('comp', {}, 7), compMeters(-14, 1)));
    expect(t).toContain('SC -14.0 dB');
    expect(t).not.toContain('IN -14.0 dB');
  });
  it('records only finite numbers', () => {
    for (const f of [
      fx(),
      fx('comp', { thr: -60, ratio: 1, gain: 12 }),
      fx('comp', { thr: 0, ratio: 0.1 }),
    ]) {
      const c = draw(f, compMeters(-10, 1), true, 0.25, -3.2);
      for (const [name, args] of c.calls)
        for (const a of args) if (typeof a === 'number') expect(Number.isFinite(a), `${f.type} ${name}(${args})`).toBe(true);
    }
  });
  it('draws the level and GR histories once two samples exist, not before', () => {
    const drawWith = (n: number) => {
      const v = new DynViz();
      for (let i = 0; i < n; i++) v.update(fx(), frame(i + 1, compMeters(-10)));
      const ctx = patchCanvasRecording();
      const g = document.createElement('canvas').getContext('2d') as CanvasRenderingContext2D;
      v.draw(g, 600, 240, fx());
      return ctx;
    };
    expect(texts(drawWith(1)).length).toBe(4); // the three readouts and the threshold's tag
    expect(texts(drawWith(2)).length).toBe(4); // histories draw, but add no text
    expect(drawWith(2).calls.filter(([nm]) => nm === 'fill').length).toBeGreaterThan(1);
  });
  it('survives an all-zero frame and extreme parameters', () => {
    expect(() => texts(draw(fx('comp', { gain: 24, thr: 0, ratio: 20 }), new Float32Array(4), false))).not.toThrow();
    expect(() => texts(draw(fx('comp', { thr: -60, ratio: 1 }), new Float32Array(4), true, 1, -24))).not.toThrow();
  });
});

describe('the threshold line', () => {
  const G = waveGeom(600, 240), at = (db: number, side: number) => G.mid + side * waveY(db, COMP_FLOOR, G);
  it('is found on both halves and follows the pointer exactly', () => {
    for (const side of [-1, 1]) {
      expect(onWaveLine(at(-18, side), -18, COMP_FLOOR, G)).toBe(true);
      expect(waveDrag(-18, at(-18, side), at(-30, side), COMP_FLOOR, G)).toBeCloseTo(-30, 5);
    }
    expect(onWaveLine(G.mid, -18, COMP_FLOOR, G)).toBe(false);
  });
  it('stops at the ends', () => {
    expect(waveDrag(-18, at(-18, -1), -900, COMP_FLOOR, G)).toBe(0);
    expect(waveDrag(-18, at(-18, -1), G.mid + 900, COMP_FLOOR, G)).toBe(COMP_FLOOR);
  });
});
