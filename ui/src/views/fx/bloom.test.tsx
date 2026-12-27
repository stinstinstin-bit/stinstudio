// The Bloom visualisation: the redraw gate, how grain and resonator meters are decoded into the
// cloud trails and the ringing mode lines, the three zone titles (with "off" when bypassed or
// the mix is closed), and the cloud geometry the spray/pitch handles live on.
import { beforeAll, describe, expect, it } from 'vitest';
import type { FxFrame } from '../../api/telemetry';
import type { Fx } from '../../api/types';
import { patchCanvasRecording, texts } from '../../test/canvasRecorder';
import { BloomViz, bloomGeom, bloomHit, cloudBack, cloudSt, cloudX, cloudY, sprayEdge } from './bloom';

beforeAll(() => {
  patchCanvasRecording();
  (globalThis as Record<string, unknown>).Path2D ??= class {
    moveTo() {} lineTo() {} rect() {} arc() {} closePath() {} bezierCurveTo() {} quadraticCurveTo() {} addPath() {}
  };
});

const fx = (bypass = false, params: Record<string, number> = {}): Fx =>
  ({ type: 'bloom', bypass, params, name: 'Bloom' } as unknown as Fx);

const frame = (seq: number, meters: Float32Array = new Float32Array(32), loud = true): FxFrame => ({
  id: 1, inPeak: loud ? 0.5 : 0, outPeak: loud ? 0.4 : 0, grDb: 0,
  meters, specIn: new Float32Array(128), specOut: new Float32Array(128),
  scopeIn: new Float32Array(256), scopeOut: new Float32Array(256),
  xy: new Float32Array(2048), xyN: 0, seq, at: 0,
});

const draw = (f: Fx, v0?: BloomViz) => {
  const v = v0 ?? new BloomViz();
  const ctx = patchCanvasRecording(); // fresh recording per draw, so texts are this picture only
  const g = document.createElement('canvas').getContext('2d') as CanvasRenderingContext2D;
  v.draw(g, 600, 300, f);
  return ctx;
};

const modes = (v: BloomViz): Map<number, number> => (v as unknown as { modes: Map<number, number> }).modes;

describe('BloomViz.update (the redraw gate)', () => {
  it('lets a new telemetry seq through, blocks a repeated one, and nothing at all on null', () => {
    const v = new BloomViz();
    const f = fx();
    expect(v.update(f, null)).toBe(false);
    expect(v.update(f, frame(1))).toBe(true);
    expect(v.update(f, frame(1))).toBe(false);
  });
});

describe('BloomViz.update (what it keeps)', () => {
  it('decodes a resonator mode from the packed meter and follows it up fast, lets it fall slowly', () => {
    const v = new BloomViz();
    const f = fx();
    // [12..28) holds round(midi · 10) + level: 600.5 is midi 60 ringing at 0.5
    const m = new Float32Array(32);
    m[12] = 600.5;
    v.update(f, frame(1, m));
    expect(modes(v).get(600)).toBeCloseTo(0.5, 5);
    m[12] = 600.8;
    v.update(f, frame(2, m));
    expect(modes(v).get(600)).toBeCloseTo(0.8, 3);
    m[12] = 0; // the mode stopped ringing: it fades, it does not vanish
    v.update(f, frame(3, m, false));
    expect(modes(v).get(600)).toBeCloseTo(0.6, 3);
  });
  it('smooths the shimmer and grain-bus peaks toward the new reading', () => {
    const v = new BloomViz();
    const m = new Float32Array(32);
    m[28] = 1; m[29] = 0.5;
    v.update(fx(), frame(1, m));
    const s = v as unknown as { shim: number; gLevel: number };
    expect(s.shim).toBeCloseTo(0.4, 5);
    expect(s.gLevel).toBeCloseTo(0.2, 5);
  });
});

describe('BloomViz.ingest (the grain trail)', () => {
  it('decodes a grain into pitch, seconds back and direction, and keeps the trail bounded', () => {
    const v = new BloomViz();
    const m = new Float32Array(32);
    m[0] = -50.5; // backwards grain: st 2, halfway into the 4 s buffer
    m[1] = 49.25; // forward grain: st 1, one second back
    v.ingest(frame(1, m));
    const trail = (v as unknown as { trail: { st: number; back: number; rev: boolean }[][] }).trail;
    const last = trail[trail.length - 1];
    expect(last.map(g => g.st).sort()).toEqual([1, 2]);
    expect(last.find(g => g.st === 2)!.rev).toBe(true);
    expect(last.find(g => g.st === 2)!.back).toBeCloseTo(0.5 / 0.999 * 4, 2);
    for (let k = 0; k < 20; k++) v.ingest(frame(k + 2, m));
    expect((v as unknown as { trail: unknown[] }).trail.length).toBeLessThanOrEqual(14);
  });
});

describe('BloomViz.draw', () => {
  it('titles all three zones, with the cloud rate and grain size next to it', () => {
    const out = texts(draw(fx()));
    expect(out).toContain('Grains');
    expect(out).toContain('Resonate');
    expect(out).toContain('Shimmer');
    expect(out.some(s => s.includes('18/s') && s.includes('240 ms'))).toBe(true);
  });
  it('shows the synced grain spacing as a note value, and "held" while the cloud is frozen', () => {
    const synced = texts(draw(fx(false, { gsync: 4 })));
    expect(synced.some(s => s.includes('1/4'))).toBe(true);
    const held = texts(draw(fx(false, { ghold: 1 })));
    expect(held.some(s => s.includes('held'))).toBe(true);
  });
  it('reads the resonator key from the song, and admits it has none yet', () => {
    // the key line only shows while the resonator is open
    expect(texts(draw(fx())).some(s => s.includes('off'))).toBe(true); // rmix defaults closed
    expect(texts(draw(fx(false, { rmix: 100 })))).toContain('no song key · on C');
  });
  it('reads the shimmer interval and loop time, free or synced', () => {
    const free = texts(draw(fx()));
    expect(free.some(s => s.includes('+12') && s.includes('180 ms'))).toBe(true);
    const synced = texts(draw(fx(false, { ssync: 4 })));
    expect(synced.some(s => s.includes('+12') && s.includes('1/4'))).toBe(true);
  });
  it('dims every zone to "off" when bypassed, even with all mixes open', () => {
    const out = texts(draw(fx(true, { gmix: 100, rmix: 100, smix: 100 })));
    expect(out.filter(s => s === 'off').length).toBe(3);
    const live = texts(draw(fx(false, { gmix: 100, rmix: 100, smix: 100 })));
    expect(live.filter(s => s === 'off').length).toBe(0);
  });
  it('draws the cloud clock: seconds back, "now", and the spray window', () => {
    const out = texts(draw(fx()));
    expect(out).toContain('1 s');
    expect(out).toContain('now');
    expect(out).toContain('465 ms'); // the spray edge: 0.45 + the 15 ms minimum jitter
  });
  it('survives an all-zero frame, an empty trail and extreme knob values', () => {
    expect(() => texts(draw(fx(), new BloomViz()))).not.toThrow();
    expect(() => texts(draw(fx(false, {
      gsize: 800, gdens: 48, gsync: 6, gpitch: 24, gpmode: 4, gpspray: 100, rmix: 100, rvoice: 2,
      rdecay: 12, rinharm: 100, smix: 100, spitch: 6, samt: 100, sfb: 100, sdiff: 100, stime: 1500, ssync: 6,
    })))).not.toThrow();
  });
});

describe('bloom cloud geometry', () => {
  it('maps seconds back and semitones both ways, clamping the pitch at the ±24 st readout', () => {
    const g = bloomGeom(600, 300);
    expect(cloudBack(g, cloudX(g, 2))).toBeCloseTo(2, 5);
    expect(cloudBack(g, g.cloud.x)).toBe(4);
    expect(cloudBack(g, cloudX(g, 0))).toBe(0);
    expect(cloudSt(g, cloudY(g, 7))).toBeCloseTo(7, 5);
    expect(cloudSt(g, -9999)).toBe(24); // above the cloud top reads as the +24 st edge
    expect(sprayEdge({ gSpray: 3.9 } as never)).toBeCloseTo(3.915, 5);
    expect(sprayEdge({ gSpray: 9 } as never)).toBe(4); // never past the buffer length
  });
  it('points at the spray edge first, then the base pitch line', () => {
    const f = fx();
    const g = bloomGeom(600, 300);
    const ex = cloudX(g, sprayEdge({ gSpray: 0.45, gSize: 0.24 } as never));
    expect(bloomHit(f, ex, g.cloud.y + 5, 600, 300)).toBe('gspray');
    expect(bloomHit(f, ex + 20, cloudY(g, 0), 600, 300)).toBe('gpitch');
    expect(bloomHit(f, g.cloud.x - 30, 100, 600, 300)).toBeNull();
  });
});
