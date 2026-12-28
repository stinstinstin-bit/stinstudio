// The saturator window: which frames get through, how the live trace is lined up with the input
// (the measured lag) and how much harmonics the stage is judged to add, and the readouts.
import { beforeAll, describe, expect, it } from 'vitest';
import { SCOPE_LEN, type FxFrame } from '../../api/telemetry';
import type { Fx } from '../../api/types';
import { t as tr } from '../../lib/i18n';
import { patchCanvasRecording, texts } from '../../test/canvasRecorder';
import { SatViz } from './satDelay';

beforeAll(() => {
  patchCanvasRecording();
  (globalThis as Record<string, unknown>).Path2D ??= class {
    moveTo() {} lineTo() {} rect() {} arc() {} closePath() {} bezierCurveTo() {} quadraticCurveTo() {} addPath() {} roundRect() {}
  };
});

const fx = (bypass = false, params: Record<string, number> = {}): Fx =>
  ({ type: 'sat', bypass, params, name: 'Saturator' } as unknown as Fx);

const sine = (shift = 0, bend: (x: number) => number = x => x) => {
  const a = new Float32Array(SCOPE_LEN);
  for (let i = 0; i < SCOPE_LEN; i++) a[i] = bend(Math.sin(2 * Math.PI * (i - shift) / 32));
  return a;
};

const frame = (seq: number, out = sine(), loud = true): FxFrame => ({
  id: 1, inPeak: loud ? 0.5 : 0, outPeak: loud ? 0.4 : 0, grDb: 0, meters: new Float32Array(32),
  specIn: new Float32Array(128), specOut: new Float32Array(128),
  scopeIn: sine(), scopeOut: out,
  xy: new Float32Array(2048), xyN: 0, seq, at: 0,
});

const draw = (params: Record<string, number> = {}, out = sine(), bypass = false, loud = true) => {
  const v = new SatViz();
  v.update(fx(bypass, params), frame(1, out, loud));
  const ctx = patchCanvasRecording(); // fresh recording per draw, so texts are this picture only
  const g = document.createElement('canvas').getContext('2d') as CanvasRenderingContext2D;
  v.draw(g, 600, 240, fx(bypass, params));
  return { ctx, v };
};

describe('SatViz.update (the redraw gate)', () => {
  it('lets a new telemetry seq through, blocks a repeated one, and nothing at all on null', () => {
    const v = new SatViz();
    const a = frame(1);
    expect(v.update(fx(), a)).toBe(true);
    expect(v.update(fx(), a)).toBe(false);
    expect(v.update(fx(), null)).toBe(false);
  });
  it('holds the picture open for two silent frames after sound, then parks it', () => {
    const v = new SatViz();
    expect(v.update(fx(), frame(1, sine(), true))).toBe(true);
    const silent = frame(2, sine(), false);
    expect(v.update(fx(), silent)).toBe(true);
    expect(v.update(fx(), frame(3, sine(), false))).toBe(true);
    expect(v.update(fx(), frame(4, sine(), false))).toBe(false);
  });
});

describe('the transfer trace alignment', () => {
  it('finds the delay between input and output, so a delayed stage still draws its curve', () => {
    const v = new SatViz();
    v.update(fx(), frame(1, sine(4))); // output delayed by 4 samples
    const s = v as unknown as { xin: Float32Array; xout: Float32Array; head: number };
    const base = s.head * (SCOPE_LEN - 48);
    // stored aligned pairs sit on the diagonal of a linear stage
    expect(s.xin[base + 8]).toBeCloseTo(s.xout[base + 8], 5);
  });
  it('never matches the sound half a wave off, upside down', () => {
    const v = new SatViz();
    v.update(fx(), frame(1, sine(1, x => 0.8 * x)));
    const s = v as unknown as { xin: Float32Array; xout: Float32Array; head: number };
    const base = s.head * (SCOPE_LEN - 48);
    let c = 0; for (let i = 0; i < SCOPE_LEN - 48; i++) c += s.xin[base + i] * s.xout[base + i];
    expect(c).toBeGreaterThan(0);
  });
  it('judges a clean stage as adding no harmonics and a bent one as working', () => {
    const clean = new SatViz();
    clean.update(fx(), frame(1, sine(4)));
    expect((clean as unknown as { amount: number }).amount).toBeLessThan(0.01);
    const bent = new SatViz();
    bent.update(fx(), frame(1, sine(4, x => Math.tanh(2.5 * x))));
    expect((bent as unknown as { amount: number }).amount).toBeGreaterThan(0.03);
    // the added-harmonics history keeps the newest reading last
    const hist = (bent as unknown as { hist: Float32Array }).hist;
    expect(hist[hist.length - 1]).toBeGreaterThan(0.03);
  });
  it('stops counting harmonics when the input goes silent', () => {
    const v = new SatViz();
    v.update(fx(), frame(1, sine(4, x => Math.tanh(2.5 * x))));
    const working = (v as unknown as { amount: number }).amount;
    v.update(fx(), frame(2, sine(4, x => Math.tanh(2.5 * x)), false));
    const s = v as unknown as { amount: number; kept: number };
    expect(s.kept).toBe(0);
    expect(s.amount).toBeLessThan(working); // smoothed toward zero
  });
});

describe('SatViz.draw', () => {
  it('names the style and the drive, and offers the added-harmonics history', () => {
    const { ctx } = draw({ drive: 40 }, sine(), false, false); // no signal yet: the share reads —
    const t = texts(ctx);
    expect(t.some(s => /DRIVE \+\d/.test(s))).toBe(true);
    expect(t).toContain(tr('c.viz.addedHarmonics') + ' —'); // nothing judged before a signal
    expect(t).toContain(tr('c.viz.harmonics6s'));
    expect(t).toContain('25 %');
    expect(t).toContain(tr('c.viz.in'));
    expect(t).toContain(tr('c.viz.out'));
  });
  it('shows the measured harmonic share once a signal runs, but not when bypassed', () => {
    const live = texts(draw({ drive: 40 }, sine(4, x => Math.tanh(2.5 * x))).ctx);
    expect(live.some(s => s.includes(tr('c.viz.addedHarmonics')) && !s.endsWith('—'))).toBe(true);
    const bypassed = texts(draw({ drive: 40 }, sine(4, x => Math.tanh(2.5 * x)), true).ctx);
    expect(bypassed.some(s => s.includes(tr('c.viz.addedHarmonics')) && s.endsWith('—'))).toBe(true);
  });
  it('draws the log frequency grid behind the spectrum', () => {
    const { ctx } = draw();
    const t = texts(ctx);
    for (const f of ['30', '100', '1k', '10k']) expect(t).toContain(f);
  });
  it('survives an all-zero frame and extreme parameters', () => {
    const v = new SatViz();
    v.update(fx(), frame(1, new Float32Array(SCOPE_LEN), false));
    const ctx = patchCanvasRecording();
    const g = document.createElement('canvas').getContext('2d') as CanvasRenderingContext2D;
    expect(() => v.draw(g, 600, 240, fx(false, { drive: 100, style: 4 }))).not.toThrow();
    expect(texts(ctx).length).toBeGreaterThan(0);
  });
});
