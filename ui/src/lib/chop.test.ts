import { describe, expect, it } from 'vitest';
import suite from '../api/suiteCatalog.json';
import type { PulseCatalog, SuiteInstCatalog } from '../api/types';
import { autoSampleTakes, canAutoSample, chopFull, MODE_MULTI, withChop, withChopOn, withChopParam, withChopPreset, chopOf } from './chop';
import { styleGroups } from './pulse';

const chop = (suite as unknown as { chop: SuiteInstCatalog }).chop;
const pulse = (suite as unknown as { pulse: PulseCatalog }).pulse;

describe('Chop and Pulse on channels', () => {
  it('Classic at its neutral settings plays the sampler path; a moved face row or another mode plays Chop (cstudio.rs is_full)', () => {
    expect(chopFull(chop, { params: { mode: 2 } })).toBe(false);
    expect(chopFull(chop, { params: { mode: 2, snap: -30 } })).toBe(true);
    expect(chopFull(chop, { params: { mode: 0 } })).toBe(true);
    expect(chop.face.faces).toHaveLength(5);
  });

  it('Chop goes on a sampler channel and comes off again', () => {
    const c = { id: 1, kind: 'sample', name: 'S', color: '#fff', source: 3, sampler: {}, vol: 1, pan: 0, mute: false, solo: false, insert: null, root: 60 } as never;
    const on = withChopOn(chop, c);
    expect(chopOf(on)?.preset).toBe(0);
    expect(on.root).toBe(36); // the first slice's key: a hit on the grid is heard
    expect(chopOf(withChop(on, null))).toBeNull();
  });

  it('Multi with a zone map plays Chop; the map stays through row and preset changes', () => {
    const multi = { sfz: '<region> sample=src7', from: 'Pad' };
    expect(chopFull(chop, { params: { mode: 1 } })).toBe(false);
    expect(chopFull(chop, { params: { mode: 1 }, multi })).toBe(true);
    const c = { id: 1, kind: 'sample', name: 'S', color: '#fff', source: 7, sampler: {}, vol: 1, pan: 0, mute: false, solo: false, insert: null, root: 60, chop: { params: { mode: 1 }, multi } } as never;
    expect(chopOf(withChopParam(c, 'pitch', 2))?.multi).toEqual(multi);
    expect(chopOf(withChopPreset(chop, c, 0))?.multi).toEqual(multi);
    expect(chop.params.find(d => d.id === 'rr_mode')?.options).toEqual(['Forward', 'Random', 'No repeat']);
  });

  it('Multi has Velocity Morph as its sixth big control, off by default, and it keeps the map', () => {
    const morph = chop.params.find(d => d.id === 'morph');
    expect(morph).toMatchObject({ label: 'Velocity Morph', min: 0, max: 100, def: 0, unit: '%' });
    expect(chop.face.faces[MODE_MULTI][5]).toBe('morph');
    expect(chop.face.tips.morph).toBeTruthy();
    // Velocity stays in All controls
    expect(chop.params.some(d => d.id === 'vel_amt')).toBe(true);
    const multi = { sfz: '<region> sample=src7', from: 'Keys' };
    const c = { id: 1, kind: 'sample', name: 'S', color: '#fff', source: 7, sampler: {}, vol: 1, pan: 0, mute: false, solo: false, insert: null, root: 60, chop: { params: { mode: 1 }, multi } } as never;
    const on = chopOf(withChopParam(c, 'morph', 70));
    expect(on?.params.morph).toBe(70);
    expect(on?.multi).toEqual(multi);
  });

  it('auto-sampling counts its takes and is offered on instrument channels', () => {
    expect(autoSampleTakes({ lo: 36, hi: 96, step: 3, layers: 3, rr: 1 })).toBe(63);
    expect(autoSampleTakes({ lo: 60, hi: 50, step: 3, layers: 3, rr: 1 })).toBe(0);
    const ch = (kind: string) => ({ id: 1, kind, name: 'X', color: '#fff', vol: 1, pan: 0, mute: false, solo: false, insert: null, root: 60 }) as never;
    expect(canAutoSample(ch('synth'))).toBe(true);
    expect(canAutoSample(ch('plugin'))).toBe(true);
    expect(canAutoSample(ch('sample'))).toBe(false);
  });

  it('Pulse lists its 75 styles in their groups, UK and African and Latin among them', () => {
    const g = styleGroups(pulse);
    expect(g.reduce((n, x) => n + x.styles.length, 0)).toBe(75);
    expect(g.find(x => x.group === 'UK')!.styles.map(s => s.name)).toContain('UKG 2-step');
    expect(g.find(x => x.group === 'African and Latin')!.styles.map(s => s.name)).toContain('Afro house');
  });
});
