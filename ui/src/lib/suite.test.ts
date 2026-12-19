import { describe, expect, it } from 'vitest';
import engine from './__fixtures__/fx-catalog.json';
import { mockCatalog } from '../api/mockData';
import type { Fx, ParamDef, SuiteFace } from '../api/types';
import { applyOp } from './applyOps';
import { faceIds, presetPicks, presetTags, restoredFx, rowGroups, SUITE_KINDS } from './suite';

type Eng = { types: Record<string, { name: string; params: ParamDef[] }>; presets: Record<string, { name: string; params: Record<string, number> }[]>; suite: Record<string, SuiteFace>; order: string[] };
const eng = engine as unknown as Eng;
const row = (p: ParamDef) => [p.id, p.label, p.def, p.min, p.max, p.unit, p.log, p.options ?? null];

describe('suite effects (Forge, Expanse, Lens, Contour, Grip, Carve, Crest, Gyre, Lyric, Grove)', () => {
  it.each(SUITE_KINDS)('%s: the mock catalog matches the engine (params, presets, face)', kind => {
    const mine = mockCatalog();
    expect(mine.types[kind]!.params.map(row)).toEqual(eng.types[kind].params.map(row));
    expect(mine.types[kind]!.name).toBe(eng.types[kind].name);
    expect(mine.presets[kind]!.map(p => [p.name, p.params])).toEqual(eng.presets[kind].map(p => [p.name, p.params]));
    expect(mine.suite![kind]).toEqual(eng.suite[kind]);
  });

  it('the add menu order is the engine\'s', () => {
    expect(eng.order.filter(k => (SUITE_KINDS as readonly string[]).includes(k))).toEqual(['lyric', 'carve', 'grip', 'forge', 'contour', 'gyre', 'grove', 'expanse', 'crest', 'lens']);
  });

  it.each(SUITE_KINDS)('%s: every face control is a row, every mode has a face, Start here is not empty', kind => {
    const face = eng.suite[kind], ids = new Set(eng.types[kind].params.map(p => p.id));
    for (const f of face.faces) { expect(f).toHaveLength(8); for (const id of f) expect(ids.has(id), id).toBe(true); }
    // a mode with its own faces (Grip's Legacy) comes after the others
    if (face.mode) expect(eng.types[kind].params.find(p => p.id === face.mode)!.options).toHaveLength(face.faces.length + (face.sub ? 1 : 0));
    if (face.sub) {
      expect(face.sub.at).toBe(face.faces.length);
      for (const f of face.sub.faces) { expect(f.length).toBeLessThanOrEqual(8); for (const id of f) expect(ids.has(id), id).toBe(true); }
    }
    expect(face.presets).toHaveLength(eng.presets[kind].length);
    expect(presetPicks(face, { startHere: true }).length).toBeGreaterThan(0);
    expect(presetTags(face)).not.toContain('Start here');
  });

  it('the face follows the mode', () => {
    const face = eng.suite.expanse, fx = (mode: number): Fx => ({ id: 1, type: 'expanse', bypass: false, params: { mode } });
    expect(faceIds(face, fx(0))).toEqual(face.faces[0]);
    expect(faceIds(face, fx(2))).toEqual(face.faces[2]);
    expect(faceIds(face, fx(9))).toEqual(face.faces[face.faces.length - 1]);
  });

  it('Grip\'s Legacy face follows the old effect it runs', () => {
    const face = eng.suite.grip, sub = face.sub!;
    const fx = (legacy: number): Fx => ({ id: 1, type: 'grip', bypass: false, params: { mode: sub.at, legacy } });
    expect(faceIds(face, fx(0))).toEqual(sub.faces[0]);
    expect(faceIds(face, fx(3))).toEqual(sub.faces[3]);
    expect(faceIds(face, { ...fx(0), params: { mode: 0 } })).toEqual(face.faces[0]);
  });

  it('All controls groups rows by their id\'s first part, in table order', () => {
    const p = (id: string): ParamDef => ({ id, label: id, min: 0, max: 1, def: 0, unit: '', log: false });
    const g = rowGroups([p('mix'), p('drive.b1.fb'), p('mode'), p('drive.b2.fb'), p('tape.speed'), p('lfo1.rate'), p('lfo2.rate')]);
    expect(g.map(x => [x.group, x.rows.map(r => r.id)])).toEqual([['', ['mix', 'mode']], ['drive', ['drive.b1.fb', 'drive.b2.fb']], ['tape', ['tape.speed']], ['lfo', ['lfo1.rate', 'lfo2.rate']]]);
  });

  it('Restore original sound brings the old effect back in place, its automation on the old ids', () => {
    const up: Fx = { id: 7, type: 'expanse', bypass: true, mix: 0.5, key: 3, params: {}, original: { id: 7, type: 'reverb', bypass: false, params: { size: 1 } } };
    expect(restoredFx(up)).toEqual({ id: 7, type: 'reverb', bypass: true, mix: 0.5, params: { size: 1 } });
    expect(restoredFx({ ...up, original: undefined })).toBeNull();
    const p = {
      inserts: [{ id: 0, fx: [] }, { id: 1, fx: [up] }], automations: [{ id: 9, target: { kind: 'fx', fxId: 7, param: 'c.rev.size' } }],
    } as unknown as Parameters<typeof applyOp>[0];
    applyOp(p, { op: 'restoreFx', fxId: 7 });
    expect(p.inserts[1].fx[0].type).toBe('reverb');
    expect(p.automations![0].target).toEqual({ kind: 'fx', fxId: 7, param: 'size' });
    expect(() => applyOp(p, { op: 'restoreFx', fxId: 7 })).toThrow('effect 7 has no original to restore');
  });
});
