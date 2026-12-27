// Pitch Correct, drawn like a hardware tuner: which frames the meter reacts to, what it holds
// between phrases, and what a user reads (target note, cents, key ribbon, BYPASS).
import { beforeAll, describe, expect, it } from 'vitest';
import type { FxFrame } from '../../api/telemetry';
import type { Fx } from '../../api/types';
import { hzToMidi } from '../../lib/pitch';
import { t as tr } from '../../lib/i18n';
import { patchCanvasRecording, texts } from '../../test/canvasRecorder';
import { TuneViz } from './tune';

beforeAll(() => {
  patchCanvasRecording();
  (globalThis as Record<string, unknown>).Path2D ??= class {
    moveTo() {} lineTo() {} rect() {} arc() {} closePath() {} bezierCurveTo() {} quadraticCurveTo() {} addPath() {} roundRect() {}
  };
});

const fx = (bypass = false, params: Record<string, number> = {}): Fx =>
  ({ type: 'tune', bypass, params, name: 'Pitch Correct' } as unknown as Fx);

const frame = (seq: number, meters: Float32Array): FxFrame => ({
  id: 1, inPeak: 0.5, outPeak: 0.4, grDb: 0, meters,
  specIn: new Float32Array(128), specOut: new Float32Array(128),
  scopeIn: new Float32Array(256), scopeOut: new Float32Array(256),
  xy: new Float32Array(2048), xyN: 0, seq, at: 0,
});

/** A voiced frame singing `hz`, heard `inC` cents off, corrected `corr` cents, confidence c. */
const sung = (seq: number, hz: number, inC = 20, corr = -15, conf = 1) => {
  const m = new Float32Array(6);
  m[0] = hz; m[1] = hz * Math.pow(2, -inC / 1200); m[2] = hz; m[3] = conf; m[4] = inC; m[5] = corr;
  return frame(seq, m);
};

const draw = (steps: Array<[FxFrame, number]>, params: Record<string, number> = {}, bypass = false) => {
  const v = new TuneViz();
  steps.forEach(([a, now]) => v.update(fx(bypass, params), a, now));
  const ctx = patchCanvasRecording(); // fresh recording per draw, so texts are this picture only
  const g = document.createElement('canvas').getContext('2d') as CanvasRenderingContext2D;
  v.draw(g, 600, 240, fx(bypass, params), null, { selBand: null, fxId: 1, now: 1000 });
  return ctx;
};

describe('TuneViz.update', () => {
  it('reacts to a new voiced frame, and not to the same seq twice', () => {
    const v = new TuneViz();
    expect(v.update(fx(), sung(1, 440), 1000)).toBe(true);
    // the same seq is ignored even when the pitch under it changed: the kept target stays 440's
    expect(v.update(fx(), sung(1, 550), 1100)).toBe(true); // held live for 250 ms, so still redrawing
    expect((v as unknown as { target: number }).target).toBe(Math.round(hzToMidi(440)));
    // the new pitch only lands with a new seq
    expect(v.update(fx(), sung(2, 550), 1150)).toBe(true);
    expect((v as unknown as { target: number }).target).toBe(Math.round(hzToMidi(550)));
    expect(v.update(fx(), null, 1200)).toBe(true);
  });
  it('holds the last note briefly after a phrase, then sends everything home', () => {
    const v = new TuneViz();
    v.update(fx(), sung(1, 440), 1000);
    expect(v.update(fx(), null, 1200)).toBe(true); // still inside the 250 ms hold
    const s = v as unknown as { inC: number; corrC: number; conf: number; target: number };
    expect(s.inC).toBe(20);
    expect(s.target).toBe(Math.round(hzToMidi(440)));
    expect(v.update(fx(), null, 1400)).toBe(false); // past the hold: needles home, nothing moves
    expect(s.inC).toBe(0);
    expect(s.conf).toBe(0);
  });
  it('ignores unvoiced frames but keeps the last target', () => {
    const v = new TuneViz();
    v.update(fx(), sung(1, 440), 1000);
    const target = (v as unknown as { target: number }).target;
    const silent = new Float32Array(6); // m[0] = 0: nothing detected
    v.update(fx(), frame(2, silent), 1100);
    expect((v as unknown as { target: number }).target).toBe(target);
  });
  it('clamps the shown offsets to ±100 cents and the confidence to 0..1', () => {
    const v = new TuneViz();
    v.update(fx(), sung(1, 220, 500, 300, 4), 1000);
    const s = v as unknown as { inC: number; corrC: number; conf: number };
    expect(s.inC).toBe(100);
    expect(s.corrC).toBe(-100);
    expect(s.conf).toBe(1);
  });
});

describe('TuneViz.draw', () => {
  it('reads the sung note with its octave and the input frequency', () => {
    const t = texts(draw([[sung(1, 440, 20, 15, 1), 1000], [sung(2, 440, 20, 15, 1), 1100]]));
    expect(t).toContain(tr('c.viz.targetNote'));
    expect(t).toContain('A'); // hzToMidi(440) = 69 → A4
    expect(t).toContain('4');
    expect(t.some(s => s.includes('440.0 Hz'))).toBe(true);
    expect(t).toContain(tr('c.viz.correctionCaps'));
    expect(t).toContain('−15 c');
  });
  it('shows an empty dial before anything is sung, in any language’s quiet word', () => {
    const t = texts(draw([]));
    expect(t).toContain('—');
    expect(t).toContain('silence');
    expect(t).toContain('TRACKING');
  });
  it('writes BYPASS instead of the correction when the effect is off', () => {
    const t = texts(draw([[sung(1, 440, 20, 15, 1), 1000], [sung(2, 440, 20, 15, 1), 1100]], {}, true));
    expect(t).toContain('BYPASS');
    expect(t).not.toContain('−15 c');
  });
  it('names the key and scale, and lights the twelve-note ribbon from the key root', () => {
    const t = texts(draw([[sung(1, 440), 1000], [sung(2, 440), 1100]], { key: 2, scale: 1 }));
    expect(t).toContain('D major');
    // the ribbon lists all twelve note names, starting at D
    const notes = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
    for (const n of notes) expect(t).toContain(n);
  });
  it('survives extreme parameters and an unvoiced draw', () => {
    expect(() => texts(draw([], { key: 11, scale: 4 }))).not.toThrow();
    expect(() => texts(draw([[sung(1, 440), 1000], [sung(2, 440), 1100]], { key: 7, scale: 3 }))).not.toThrow();
  });
});
