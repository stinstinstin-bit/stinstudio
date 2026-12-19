import { describe, expect, it } from 'vitest';
import suite from '../api/suiteCatalog.json';
import type { PulseCatalog, SuiteInstCatalog } from '../api/types';
import { chopFull, withChop, withChopOn, chopOf } from './chop';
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
    expect(chopOf(withChop(on, null))).toBeNull();
  });

  it('Pulse lists its 75 styles in their groups, UK and African and Latin among them', () => {
    const g = styleGroups(pulse);
    expect(g.reduce((n, x) => n + x.styles.length, 0)).toBe(75);
    expect(g.find(x => x.group === 'UK')!.styles.map(s => s.name)).toContain('UKG 2-step');
    expect(g.find(x => x.group === 'African and Latin')!.styles.map(s => s.name)).toContain('Afro house');
  });
});
