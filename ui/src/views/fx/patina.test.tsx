// The Patina visualisation: the redraw gate, which readings each column keeps (and the "keep the
// last value" rule for Digital and Wear), the click-rate counter fed at decode time, the captions
// under the panels, the pre-telemetry fallback to what the knobs ask for, and the bypass dimming.
import { beforeAll, describe, expect, it } from 'vitest';
import type { FxFrame } from '../../api/telemetry';
import type { Fx } from '../../api/types';
import { patchCanvasRecording, texts } from '../../test/canvasRecorder';
import { PatinaViz } from './patina';

beforeAll(() => {
  patchCanvasRecording();
  (globalThis as Record<string, unknown>).Path2D ??= class {
    moveTo() {} lineTo() {} rect() {} arc() {} closePath() {} bezierCurveTo() {} quadraticCurveTo() {} addPath() {}
  };
});

const fx = (opts: { bypass?: boolean; params?: Record<string, number> } = {}): Fx =>
  ({ type: 'patina', bypass: opts.bypass ?? false, params: opts.params ?? {}, name: 'Patina' } as unknown as Fx);

const frame = (seq: number, meters: Float32Array = new Float32Array(17), loud = true): FxFrame => ({
  id: 1, inPeak: loud ? 0.5 : 0, outPeak: loud ? 0.4 : 0, grDb: 0,
  meters, specIn: new Float32Array(128), specOut: new Float32Array(128),
  scopeIn: new Float32Array(256), scopeOut: new Float32Array(256),
  xy: new Float32Array(2048), xyN: 0, seq, at: 0,
});

const draw = (f: Fx, v0?: PatinaViz) => {
  const v = v0 ?? new PatinaViz();
  const ctx = patchCanvasRecording(); // fresh recording per draw, so texts are this picture only
  const g = document.createElement('canvas').getContext('2d') as CanvasRenderingContext2D;
  v.draw(g, 600, 220, f);
  return ctx;
};

describe('PatinaViz.update (the redraw gate)', () => {
  it('lets a new telemetry seq through, blocks a repeated one, and nothing at all on null', () => {
    const v = new PatinaViz();
    const f = fx();
    expect(v.update(f, null)).toBe(false);
    expect(v.update(f, frame(1))).toBe(true);
    expect(v.update(f, frame(1))).toBe(false);
  });
});

describe('PatinaViz.update (what it keeps)', () => {
  it('copies the five module amounts and follows the drive input halfway each frame', () => {
    const v = new PatinaViz();
    const m = new Float32Array(17);
    m[10] = 0.5; m[11] = 0.6; m[12] = 0.7; m[13] = 0.8; m[14] = 0.9; m[3] = 0.4;
    v.update(fx(), frame(1, m));
    const s = v as unknown as { eff: Float32Array; driveIn: number };
    [0.5, 0.6, 0.7, 0.8, 0.9].forEach((want, k) => expect(s.eff[k]).toBeCloseTo(want, 5));
    expect(s.driveIn).toBeCloseTo(0.2, 5);
  });
  it('Digital and Wear keep their last setting when the engine reports zero', () => {
    const v = new PatinaViz();
    const f = fx();
    const on = new Float32Array(17);
    on[4] = 44100; on[5] = 8; on[8] = 9000; on[9] = -2.5;
    v.update(f, frame(1, on));
    v.update(f, frame(2, new Float32Array(17))); // the digital/wear modules idle now
    const s = v as unknown as { srate: number; bits: number; wearHz: number; wearGr: number };
    expect(s.srate).toBe(44100);
    expect(s.bits).toBe(8);
    expect(s.wearHz).toBe(9000);
    expect(s.wearGr).toBe(0); // the compression reading may genuinely be zero
  });
});

describe('PatinaViz.ingest (click rate)', () => {
  it('learns the clicks-per-second from the counter between decode times', () => {
    const v = new PatinaViz();
    const m = new Float32Array(17);
    m[16] = 100;
    v.ingest(frame(1, m), 1000);
    expect((v as unknown as { clickRate: number }).clickRate).toBe(0); // no earlier reading yet
    m[16] = 350; // 250 more clicks one second later
    v.ingest(frame(2, m), 2000);
    // the rate eases in (15 % of the true rate per frame)
    expect((v as unknown as { clickRate: number }).clickRate).toBeCloseTo(37.5, 5);
  });
  it('pushes each column history at every frame, newest last', () => {
    const v = new PatinaViz();
    const m = new Float32Array(17);
    m[0] = 0.25; m[1] = -30; m[6] = 0.5;
    v.ingest(frame(1, m), 1000);
    const s = v as unknown as { noise: { v: Float32Array }; cl: { v: Float32Array }; drop: { v: Float32Array }[] };
    expect(s.noise.v[s.noise.v.length - 1]).toBeCloseTo(0.25, 5);
    expect(s.cl.v[s.cl.v.length - 1]).toBeCloseTo(-30, 5);
    expect(s.drop[0].v[s.drop[0].v.length - 1]).toBeCloseTo(0.5, 5);
  });
});

describe('PatinaViz.draw', () => {
  it('titles the five modules with their amount, before any telemetry from what the knobs ask', () => {
    const out = texts(draw(fx({ params: { noise: 40, amount: 100 } })));
    expect(out).toContain('Noise');
    expect(out).toContain('Wobble');
    expect(out).toContain('Drive');
    expect(out).toContain('Digital');
    expect(out).toContain('Wear');
    expect(out).toContain('40%'); // noise, from the knob
    expect(out.filter(s => s === 'off').length).toBe(4); // the other four are at zero
  });
  it('reads the amounts from the engine once telemetry arrives', () => {
    const v = new PatinaViz();
    const m = new Float32Array(17);
    m[10] = 0.75; m[13] = 0.5;
    v.update(fx(), frame(1, m));
    const out = texts(draw(fx(), v));
    expect(out).toContain('75%');
    expect(out).toContain('50%');
  });
  it('reads the Digital column from the live sample rate and bit depth, not the knob', () => {
    const knob = texts(draw(fx({ params: { srate: 8000, bits: 4 } })));
    expect(knob.some(s => s.includes('8.0 kHz') && s.includes('4.0 bit'))).toBe(true);
    const v = new PatinaViz();
    const m = new Float32Array(17);
    m[4] = 22050; m[5] = 6;
    v.update(fx(), frame(1, m));
    const live = texts(draw(fx(), v));
    expect(live.some(s => s.includes('22 kHz') && s.includes('6.0 bit'))).toBe(true);
  });
  it('shows the click rate in the noise caption once it is known', () => {
    const v = new PatinaViz();
    const m = new Float32Array(17);
    m[16] = 0; m[10] = 0.5;
    v.ingest(frame(1, m), 1000);
    m[16] = 500;
    v.ingest(frame(2, m), 2000); // 500 clicks/s, eased to 75
    v.update(fx(), frame(1, m));
    expect(texts(draw(fx(), v)).some(s => s.includes('clicks/s'))).toBe(true);
  });
  it('dims every module to "off" when bypassed, even at full amount', () => {
    const v = new PatinaViz();
    const m = new Float32Array(17);
    m.fill(0.5);
    v.update(fx(), frame(1, m));
    const out = texts(draw(fx({ bypass: true }), v));
    expect(out.filter(s => s === 'off').length).toBe(5);
    expect(out.some(s => s.includes('%'))).toBe(false);
  });
  it('survives an all-zero frame, no telemetry and extreme knob values', () => {
    expect(() => texts(draw(fx()))).not.toThrow();
    expect(() => texts(draw(fx(), new PatinaViz()))).not.toThrow();
    expect(() => texts(draw(fx({ params: { ntype: 5, dstyle: 4, tape: 2, srate: 1000, bits: 1 } })))).not.toThrow();
  });
});
