import { describe, expect, it } from 'vitest';
import type { Project } from './types';
import { compassBlueprintOps, mockCompassAnalysis, MOCK_TEMPLATES } from './mockCompass';

function project(markers: { id: number; at: number; name: string }[] = []): Project {
  return {
    version: 3, bpm: 124, tracks: [], patterns: [], sources: [], inserts: [], loop: null, nextId: 100, markers,
    clips: [
      { id: 1, track: 0, start: 0, len: 64 },
      { id: 2, track: 1, start: 32, len: 32 },
    ],
  } as unknown as Project;
}

describe('the demo Compass (api/mockCompass)', () => {
  it('lays a template out as markers on bar lines, section markers giving way, others kept', () => {
    const p = project([{ id: 5, at: 8, name: 'Drop' }, { id: 6, at: 12, name: 'Vox in' }]);
    const ops = compassBlueprintOps(p, 'house-club', true);
    expect(ops[0]).toEqual({ op: 'removeMarker', id: 5 });
    expect(ops.some(o => o.op === 'removeMarker' && o.id === 6)).toBe(false);
    const put = ops.flatMap(o => (o.op === 'putMarker' ? [o.marker] : []));
    expect(put.map(m => m.name)).toEqual(MOCK_TEMPLATES[0].parts.map(x => x.name));
    expect(put.every(m => m.at % 4 === 0)).toBe(true);
    expect(put[1].at).toBe(32 * 4);
    expect(() => compassBlueprintOps(p, 'nope', true)).toThrow();
  });

  it('reads the energy from how many tracks play and the sections from the markers', () => {
    const a = mockCompassAnalysis(project([{ id: 5, at: 0, name: 'Intro' }, { id: 6, at: 32, name: 'Drop' }]), { template: 'house-club' });
    expect(a.energy).toHaveLength(16);
    expect(a.energy[0]).toBeLessThan(a.energy[10]);
    expect(a.markedSections.map(s => [s.startBar, s.bars, s.kind])).toEqual([[0, 8, 'intro'], [8, 8, 'drop']]);
    expect(a.target).toHaveLength(16);
  });
});
