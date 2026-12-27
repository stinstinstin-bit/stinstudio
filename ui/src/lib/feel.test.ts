import { describe, expect, it } from 'vitest';
import type { Groove, Note, Op, Pattern, Project } from '../api/types';
import { applyAll } from './applyOps';
import { applyGrooveOp, extractGroove, FACTORY_GROOVES, feelFor, grooveError, grooveFromPattern, placer } from './feel';
import { collectMelody } from './melody';
import { planMoveNotes } from './moveNotes';
import { laneFieldsOf } from './pattern';
import ENGINE from '../../../crates/engine/src/grooves.json?raw';
import UI from './grooves.json?raw';

const pat = (p: Partial<Pattern> = {}): Pattern => ({ id: 20, name: 'Beat', color: '#fff', len: 4, minLen: 4, notes: [], ...p });
const n = (step: number, x: Partial<Note> = {}): Note => ({ ch: 30, step, len: 1, p: 60, trig: false, ...x });
const project = (pt: Pattern, stin?: Project['stin']): Project => ({
  version: 2, bpm: 120, tracks: [{ id: 1, name: 'T', color: '#fff', muted: false, solo: false, arm: false, vol: 0.8, h: 56, insert: 0 }] as Project['tracks'],
  inserts: [], patterns: [pt], sources: [], clips: [], loop: null, nextId: 1000, ...(stin ? { stin } : {}),
  channels: [30, 31].map(id => ({ id, name: 'C' + id, color: '#fff', kind: 'keys', root: 60, vol: 0.8, pan: 0, keys: { instrument: 'grand-piano', release: 0, dynamics: 100 } })) as unknown as Project['channels'],
});
const G: Groove = { id: 500, name: 'G', base: 'sixteenth', points: [{}, { shift: 0.25, vel: 0.5 }, { shift: -0.125 }, { shift: 0.5, vel: 0.5 }] };
const at = (step: number, vel = 1) => ({ step, len: 1, vel });

describe('where notes play (like the engine)', () => {
  it('the factory list is the engine\'s, and every groove is valid', () => {
    expect(UI).toBe(ENGINE);
    for (const f of FACTORY_GROOVES) expect(grooveError({ ...f, id: 1 })).toBeNull();
  });
  it('a groove moves and accents notes by the formula, between steps by interpolation', () => {
    const pt = pat({ swing: 1, stinFeel: { groove: { groove: 500, timing: 0.5, velocity: 1, random: 0 } } });
    const place = placer({ stin: { grooves: [G], grooveAmount: 0.5 } }, pt);
    expect(place(30, 60, 1, at(5, 0.8))).toEqual({ step: 5 + 0.25 * 0.25, len: 1, vel: expect.closeTo(0.8 * 0.75, 6) });
    expect(place(30, 60, 0, at(0.5)).step).toBeCloseTo(0.5 + 0.125 * 0.25, 9);
  });
  it('without a groove the pattern swings, after its quantize', () => {
    const pt = pat({ swing: 0.5, stinFeel: { quantize: { 30: { grid: 1, amount: 1 } } } });
    const place = placer({}, pt);
    expect(place(30, 60, 0, at(2.9)).step).toBeCloseTo(3.25);
    expect(place(31, 60, 0, at(2.9)).step).toBe(2.9);
  });
  it('quantize keeps lengths unless it moves ends, and never makes a note vanish', () => {
    const p = (ends: boolean) => placer({}, pat({ stinFeel: { quantize: { 30: { grid: 4, amount: 1, ends } } } }));
    expect(p(false)(30, 60, 0, { step: 3.5, len: 3.75, vel: 1 })).toMatchObject({ step: 4, len: 3.75 });
    expect(p(true)(30, 60, 0, { step: 3.5, len: 3.75, vel: 1 })).toMatchObject({ step: 4, len: 4 });
    expect(p(true)(30, 60, 0, { step: 3.5, len: 0.5, vel: 1 }).len).toBe(0.5);
  });
  it('random timing is bounded and the same every time', () => {
    const place = placer({ stin: { grooves: [{ ...G, points: [{}] }] } }, pat({ stinFeel: { groove: { groove: 500, random: 1 } } }));
    const got = Array.from({ length: 16 }, (_, s) => place(30, 60, 0, at(s + 1)).step - s - 1);
    expect(Math.max(...got.map(Math.abs))).toBeLessThanOrEqual(0.5);
    expect(new Set(got).size).toBe(16);
    expect(place(30, 60, 0, at(1)).step - 1).toBe(got[0]);
  });
});

describe('taking a groove', () => {
  it('reads timing and accents from a pattern\'s notes', () => {
    const pt = pat({ notes: Array.from({ length: 16 }, (_, s) => n(s + (s % 2 ? 0.25 : 0), { v: s % 2 ? 0.5 : 1 })) });
    const g = grooveFromPattern(project(pt), 20, 30, 'sixteenth');
    expect([g.name, g.points.length]).toEqual(['Beat groove', 16]);
    expect(g.points[1]).toEqual({ shift: 0.25, vel: expect.closeTo(2 / 3, 5) });
    expect(g.points[2]).toEqual({ vel: expect.closeTo(4 / 3, 5) });
  });
  it('refuses too few hits and a grid that does not fit the bar', () => {
    expect(() => extractGroove([{ step: 0, strength: 1 }], 'sixteenth', 1, 16, 'x')).toThrow('too few hits');
    expect(() => extractGroove([{ step: 0, strength: 1 }], 'eighthTriplet', 1, 14, 'x')).toThrow('whole bars');
  });
});

describe('the pool and the feel in a project', () => {
  const put: Op = { op: 'putGroove', groove: G };
  const felt = (f: Pattern['stinFeel']): Op => ({ op: 'putPattern', pattern: pat({ notes: [n(1.2)], stinFeel: f }) });
  it('put, use, remove; an empty pool leaves no trace', () => {
    const p = applyAll(project(pat()), [put, felt({ groove: { groove: 500 }, quantize: { 30: { grid: 1, amount: 1, ends: false } } })]);
    expect(p.patterns[0].stinFeel).toEqual({ groove: { groove: 500, timing: 1, velocity: 0, random: 0 }, quantize: { 30: { grid: 1, amount: 1 } } });
    const q = applyAll(p, [{ op: 'removeGroove', id: 500 }]);
    expect(q.patterns[0].stinFeel).toEqual({ quantize: { 30: { grid: 1, amount: 1 } } });
    expect(q.stin).toBeUndefined();
    expect(applyAll(q, [{ op: 'removeChannel', id: 30 }]).patterns[0].stinFeel).toBeUndefined();
  });
  it('refuses what the engine refuses', () => {
    const bad = (...ops: Op[]) => expect(() => applyAll(project(pat()), ops)).toThrow();
    bad({ op: 'putGroove', groove: { ...G, points: [] } });
    bad({ op: 'putGroove', groove: { ...G, points: [{ shift: 0.6 }] } });
    bad({ op: 'removeGroove', id: 1 });
    bad({ op: 'setGrooveAmount', amount: 1.4 });
    bad(felt({ groove: { groove: 9 } }));
    bad(felt({ quantize: { 99: { grid: 1, amount: 1 } } }));
    bad(felt({ quantize: { 30: { grid: 0.1, amount: 1 } } }));
  });
  it('the amount is left out at 100 %', () => {
    const p = project(pat());
    applyGrooveOp(p, { op: 'setGrooveAmount', amount: 1.25 });
    expect(p.stin?.grooveAmount).toBe(1.25);
    applyGrooveOp(p, { op: 'setGrooveAmount', amount: 1 });
    expect(p.stin?.grooveAmount).toBeUndefined();
  });
  it('the quantize tool sets the channels\' feel and leaves the notes', () => {
    const notes = [n(0.25), n(1.25, { ch: 31 })], p0 = project(pat({ notes }));
    const run = (p: Project, amount: number, indices?: number[]) =>
      applyAll(p, [{ op: 'transformNotes', pattern: 20, verb: { kind: 'quantize', grid: 2, amount }, ...(indices ? { select: { kind: 'indices', indices } } : {}) }]);
    const one = run(p0, 0.5, [1]);
    expect(one.patterns[0].stinFeel).toEqual({ quantize: { 31: { grid: 2, amount: 0.5 } } });
    expect(one.patterns[0].notes.map(x => x.step)).toEqual([0.25, 1.25]);
    expect(Object.keys(run(p0, 1).patterns[0].stinFeel!.quantize!)).toEqual(['30', '31']);
    expect(run(one, 0).patterns[0].stinFeel).toBeUndefined();
  });
  it('copies of a channel\'s notes keep their feel', () => {
    const f = { groove: { groove: 500, timing: 1, velocity: 0, random: 0 }, quantize: { 30: { grid: 1, amount: 1 }, 31: { grid: 2, amount: 1 } } };
    expect(feelFor(f, [[30, 42]])).toEqual({ groove: f.groove, quantize: { 42: f.quantize[30] } });
    const pt = pat({ notes: [n(0), n(1, { ch: 31 })], stinFeel: f });
    expect(laneFieldsOf(pt, 31).stinFeel?.quantize).toEqual({ 31: f.quantize[31] });
    let id = 100;
    const ops = planMoveNotes(project(pt), pt, [1], 'B', '#fff', () => id++)!.ops as Extract<Op, { op: 'putPattern' }>[];
    expect(ops[0].pattern.stinFeel).toEqual(f);
    expect(ops[1].pattern.stinFeel).toEqual({ groove: f.groove, quantize: { 31: f.quantize[31] } });
  });
  it('the melody reference follows what plays', () => {
    const p = project(pat({ notes: [n(3.8)], stinFeel: { quantize: { 30: { grid: 4, amount: 1 } } } }));
    const clip = { track: 0, start: 0, len: 4, offset: 0, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false };
    p.clips = [{ ...clip, id: 1, kind: 'pat', ref: 20 }, { ...clip, id: 2, kind: 'audio', ref: 9 }];
    expect(collectMelody(p, p.clips[1], 30)[0].start).toBeCloseTo(0.5);
  });
});
