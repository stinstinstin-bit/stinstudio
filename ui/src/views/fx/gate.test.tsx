// The gate window: which frames get through the redraw gate, what the update keeps (detector
// level, applied gain, open/hold/closed state, sidechain flag), and what the picture reads.
import { beforeAll, describe, expect, it } from 'vitest';
import type { FxFrame } from '../../api/telemetry';
import type { Fx } from '../../api/types';
import { t as tr } from '../../lib/i18n';
import { patchCanvasRecording, count, texts } from '../../test/canvasRecorder';
import { GateViz } from './gate';

beforeAll(() => {
  patchCanvasRecording();
  (globalThis as Record<string, unknown>).Path2D ??= class {
    moveTo() {} lineTo() {} rect() {} arc() {} closePath() {} bezierCurveTo() {} quadraticCurveTo() {} addPath() {} roundRect() {}
  };
});

const fx = (key: number | null = null, params: Record<string, number> = {}, bypass = false): Fx =>
  ({ type: 'gate', bypass, params, key, name: 'Gate' } as unknown as Fx);

const frame = (seq: number, meters: Float32Array, loud = true): FxFrame => ({
  id: 1, inPeak: loud ? 0.5 : 0, outPeak: loud ? 0.4 : 0, grDb: 0, meters,
  specIn: new Float32Array(128), specOut: new Float32Array(128),
  scopeIn: new Float32Array(256), scopeOut: new Float32Array(256),
  xy: new Float32Array(2048), xyN: 0, seq, at: 0,
});

const gateMeters = (det = -20, gain = -30, state = 1, sc = 0) => {
  const m = new Float32Array(4); m[0] = det; m[1] = gain; m[2] = state; m[3] = sc; return m;
};

const draw = (meters = gateMeters(), params: Record<string, number> = {}, key: number | null = null) => {
  const v = new GateViz();
  v.update(fx(key, params), frame(1, meters));
  const ctx = patchCanvasRecording(); // fresh recording per draw, so texts are this picture only
  const g = document.createElement('canvas').getContext('2d') as CanvasRenderingContext2D;
  v.draw(g, 600, 240, fx(key, params));
  return { ctx, v };
};

describe('GateViz.update (the redraw gate)', () => {
  it('lets a new telemetry seq through, blocks a repeated one, and nothing at all on null', () => {
    const v = new GateViz();
    const a = frame(1, gateMeters());
    expect(v.update(fx(), a)).toBe(true);
    expect(v.update(fx(), a)).toBe(false);
    expect(v.update(fx(), null)).toBe(false);
  });
  it('keeps drawing through silence — the history spans the whole window', () => {
    const v = new GateViz();
    expect(v.update(fx(), frame(1, gateMeters()))).toBe(true);
    for (let s = 2; s <= 200; s++) expect(v.update(fx(), frame(s, new Float32Array(4), false))).toBe(true);
  });
});

describe('what the update keeps', () => {
  it('keeps the detector level, the applied gain, the state and the sidechain flag', () => {
    const v = new GateViz();
    v.update(fx(9), frame(1, gateMeters(-30, -70, 2, 1)));
    const s = v as unknown as { det: number; gain: number; state: number; sc: boolean };
    expect(s.det).toBe(-30);
    expect(s.gain).toBe(-70);
    expect(s.state).toBe(2);
    expect(s.sc).toBe(true); // a sidechain key and meter 3 set
    const v2 = new GateViz();
    v2.update(fx(null), frame(1, gateMeters(-30, -70, 2, 1)));
    expect((v2 as unknown as { sc: boolean }).sc).toBe(false);
  });
  it('clamps the detector to the window floor and the gain to no boost', () => {
    const v = new GateViz();
    v.update(fx(), frame(1, gateMeters(-100, 3, 0)));
    const s = v as unknown as { det: number; gain: number };
    expect(s.det).toBe(-72);
    expect(s.gain).toBe(0);
  });
  it('falls back to closed and zero gain when meter slots are missing', () => {
    const v = new GateViz();
    v.update(fx(), frame(1, new Float32Array(1))); // only meter 0 present
    const s = v as unknown as { det: number; gain: number; state: number };
    expect(s.det).toBe(0);
    expect(s.gain).toBe(0);
    expect(s.state).toBe(0);
  });
  it('pushes each frame into a wrapping history', () => {
    const v = new GateViz();
    v.update(fx(), frame(1, gateMeters(-10, -3)));
    v.update(fx(), frame(2, gateMeters(-50, -20)));
    const s = v as unknown as { ring: { gain: Float32Array; n: number } };
    expect(s.ring.n).toBe(2);
    expect(Array.from(s.ring.gain.slice(0, 2))).toEqual([-3, -20]);
  });
});

describe('GateViz.draw', () => {
  it('says open, hold or closed on the lamp, per the gate state', () => {
    expect(texts(draw(gateMeters(-20, -30, 1)).ctx)).toContain(tr('c.fx.gate.open'));
    expect(texts(draw(gateMeters(-50, -30, 2)).ctx)).toContain(tr('c.fx.gate.hold'));
    expect(texts(draw(gateMeters(-50, -30, 3)).ctx)).toContain(tr('c.fx.gate.hold'));
    const closed = texts(draw(gateMeters(-50, -30, 0)).ctx);
    expect(closed).toContain(tr('c.fx.gate.closed'));
    expect(closed).not.toContain(tr('c.fx.gate.open'));
  });
  it('reads the gain reduction, as −∞ when fully closed', () => {
    expect(texts(draw(gateMeters(-20, -3.4, 1)).ctx)).toContain('GR -3.4 dB');
    expect(texts(draw(gateMeters(-20, -120, 0)).ctx)).toContain('GR −∞ dB');
    expect(texts(draw(gateMeters(-20, 0, 1)).ctx)).toContain('GR 0.0 dB');
  });
  it('labels the detector readout SC when listening to a sidechain, IN otherwise', () => {
    expect(texts(draw(gateMeters(-30, -30, 1, 1), {}, 9).ctx)).toContain('SC -30.0 dB');
    expect(texts(draw(gateMeters(-30)).ctx)).toContain('IN -30.0 dB');
  });
  it('prints the open threshold on the picture', () => {
    expect(texts(draw(gateMeters(), { thr: -30 }).ctx)).toContain('-30.0 dB');
    expect(texts(draw(gateMeters(), { thr: -52 }).ctx)).toContain('-52.0 dB');
  });
  it('draws the detector dot on the transfer curve only when the detector has a level', () => {
    const quiet = count(draw(gateMeters(-72)).ctx, 'arc');
    const loud = count(draw(gateMeters(-20)).ctx, 'arc');
    expect(loud).toBe(quiet + 1);
  });
  it('notes sidechain listening when the listen switch is on', () => {
    expect(texts(draw(gateMeters(), { listen: 1 }).ctx)).toContain(tr('c.fx.gate.listen'));
    expect(texts(draw(gateMeters()).ctx)).not.toContain(tr('c.fx.gate.listen'));
  });
  it('survives an all-zero frame and extreme parameters', () => {
    expect(() => texts(draw(new Float32Array(4), { thr: -70, hyst: 0 }).ctx)).not.toThrow();
    expect(() => texts(draw(new Float32Array(4), { thr: 0, hyst: 40 }).ctx)).not.toThrow();
  });
});
