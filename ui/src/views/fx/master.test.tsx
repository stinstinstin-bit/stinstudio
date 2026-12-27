// The Master visualisation: which frames get through the redraw gate, the eleven meters it keeps,
// the loudness and reduction readouts that only speak while live, the balance picture's
// no-data note, and the frequency/level mapping the pointer uses.
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import type { FxFrame } from '../../api/telemetry';
import type { Fx } from '../../api/types';
import { THIRDS } from '../../lib/master';
import { t } from '../../lib/i18n';
import { setS } from '../../state/store';
import { patchCanvasRecording, texts } from '../../test/canvasRecorder';
import { MasterViz, msBalDb, msFreq, msGeom, msLvlDb } from './master';

beforeAll(() => {
  patchCanvasRecording();
  (globalThis as Record<string, unknown>).Path2D ??= class {
    moveTo() {} lineTo() {} rect() {} arc() {} closePath() {} bezierCurveTo() {} quadraticCurveTo() {} addPath() {}
  };
});

beforeEach(() => setS('project', 'bpm', 120));

const fx = (opts: { bypass?: boolean; params?: Record<string, number>; balance?: boolean } = {}): Fx =>
  ({
    type: 'master', bypass: opts.bypass ?? false, params: opts.params ?? {}, name: 'Master',
    listen: opts.balance
      ? { balance: THIRDS.map(() => -3), balanceOut: THIRDS.map(() => -1), guarded: true, target: -14, aim: -14 }
      : undefined,
  } as unknown as Fx);

const frame = (seq: number, meters: Float32Array = new Float32Array(11), loud = true, specFill = -140): FxFrame => {
  const spec = new Float32Array(128).fill(specFill);
  return {
    id: 1, inPeak: loud ? 0.5 : 0, outPeak: loud ? 0.4 : 0, grDb: 0,
    meters, specIn: spec, specOut: spec, scopeIn: new Float32Array(256), scopeOut: new Float32Array(256),
    xy: new Float32Array(2048), xyN: 0, seq, at: 0,
  };
};

const draw = (f: Fx, v0?: MasterViz) => {
  const v = v0 ?? new MasterViz();
  const ctx = patchCanvasRecording(); // fresh recording per draw, so texts are this picture only
  const g = document.createElement('canvas').getContext('2d') as CanvasRenderingContext2D;
  v.draw(g, 900, 400, f);
  return ctx;
};

describe('MasterViz.update (the redraw gate)', () => {
  it('lets a new telemetry seq through, blocks a repeated one, and nothing at all on null', () => {
    const v = new MasterViz();
    const f = fx();
    expect(v.update(f, null, 0)).toBe(false);
    const a = frame(1);
    expect(v.update(f, a, 16)).toBe(true);
    expect(v.update(f, a, 32)).toBe(false);
  });
  it('keeps drawing for thirty silent frames after sound, then parks', () => {
    const v = new MasterViz();
    const f = fx();
    v.update(f, frame(1), 16);
    for (let k = 2; k <= 31; k++) expect(v.update(f, frame(k, new Float32Array(11), false), 16 * k)).toBe(true);
    expect(v.update(f, frame(32, new Float32Array(11), false), 32 * 16)).toBe(false);
    expect(v.update(f, frame(33, new Float32Array(11), false), 33 * 16)).toBe(false);
  });
  it('says goodbye once when telemetry stops, then stops asking for redraws', () => {
    const v = new MasterViz();
    const f = fx();
    v.update(f, frame(1), 16);
    expect(v.update(f, null, 500)).toBe(true); // the spectrum falls silent
    expect(v.update(f, null, 60000)).toBe(false); // long past the fall, nothing moves
  });
  it('copies the eleven master meters, reading missing ones as zero', () => {
    const v = new MasterViz();
    const meters = new Float32Array(4);
    meters[0] = -3.1; meters[3] = -2.5;
    v.update(fx(), frame(1, meters), 16);
    const m = (v as unknown as { m: Float32Array }).m;
    expect(m[0]).toBeCloseTo(-3.1, 5);
    expect(m[3]).toBeCloseTo(-2.5, 5);
    expect(m[4]).toBe(0);
    expect(m[10]).toBe(0);
  });
});

describe('MasterViz.ingest (the history ring)', () => {
  it('records peaks and the clipper+limiter reduction once per seq', () => {
    const v = new MasterViz();
    const m = new Float32Array(11);
    m[3] = -2; m[4] = -1;
    v.ingest(frame(1, m));
    v.ingest(frame(1, m)); // the same frame twice must not double the ring
    v.ingest(frame(2, m));
    const s = v as unknown as { hPos: number; hIn: Float32Array; hGr: Float32Array };
    expect(s.hPos).toBe(2);
    expect(s.hIn[0]).toBe(0.5);
    expect(s.hGr[0]).toBe(3); // −(clip + limit), floored at 0
  });
});

describe('MasterViz.draw', () => {
  it('always titles the balance and history, and says when no listen has been made', () => {
    const out = texts(draw(fx()));
    expect(out).toContain(t('c.ms.balance'));
    expect(out).toContain(t('c.ms.noBalance'));
    expect(out).toContain(t('c.ms.history'));
    const after = texts(draw(fx({ balance: true })));
    expect(after).not.toContain(t('c.ms.noBalance'));
  });
  it('keeps the loudness readout quiet until telemetry arrives, then reads it against the aim', () => {
    const idle = texts(draw(fx()));
    expect(idle).toContain('LUFS');
    expect(idle).not.toContain('-14.2');
    const v = new MasterViz();
    const m = new Float32Array(11);
    m[5] = -14.2; m[6] = -14.2;
    v.update(fx(), frame(1, m), 16);
    const live = texts(draw(fx(), v));
    expect(live).toContain('-14.2');
    expect(live).toContain('→ -14');
  });
  it('reads the glue reduction and the clipper reduction while live, dashes before', () => {
    const v = new MasterViz();
    const m = new Float32Array(11);
    m[0] = -3.1; m[3] = -2.5;
    v.update(fx(), frame(1, m), 16);
    const live = texts(draw(fx(), v));
    expect(live).toContain('3.1');
    expect(live).toContain('2.5');
    const idle = texts(draw(fx()));
    expect(idle).toContain('–'); // the not-live dash
    expect(idle).not.toContain('2.5');
  });
  it('survives drawing with no telemetry at all and extreme knob values', () => {
    expect(() => texts(draw(fx()))).not.toThrow();
    expect(() => texts(draw(fx({ params: { tl: -60, th: -0.01, xlo: 30, xhi: 19000, target: 4 } })))).not.toThrow();
    expect(() => texts(draw(fx({ bypass: true })))).not.toThrow();
  });
});

describe('master display geometry', () => {
  it('maps the frequency axis and the two dB scales back and forth', () => {
    const G = msGeom(900, 400);
    const f = msFreq(G.bx + G.bw / 2, G);
    expect(msFreq(G.bx + Math.round((Math.log2(f / 20) / Math.log2(1000)) * G.bw), G)).toBeCloseTo(f, 5);
    expect(msFreq(G.bx, G)).toBeCloseTo(20, 5);
    expect(msFreq(G.bx + G.bw, G)).toBeCloseTo(20000, 5);
    expect(msBalDb(G.by, G)).toBeCloseTo(12);
    expect(msBalDb(G.by + G.bh, G)).toBeCloseTo(-12);
    expect(msLvlDb(G.by, G)).toBeCloseTo(0);
    expect(msLvlDb(G.by + G.bh, G)).toBeCloseTo(-60);
  });
});
