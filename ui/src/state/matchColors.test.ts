import { expect, it } from 'vitest';
import { lookColor, SWATCHES } from '../lib/color';
import { demoProject } from '../lib/factory';
import { applyAll } from '../lib/applyOps';
import type { Project } from '../api/types';
import { matchColorOps } from './matchColors';

it('an older color becomes its family, a color of the look stays', () => {
  for (const [old, now] of [['#e0a44a', '#e0a3da'], ['#4f8ef7', '#c4a9ee'], ['#5fbf8a', '#ffc2de'], ['#d9678f', '#ff8fc4'], ['#8b93a1', '#cfc4cc']]) expect(lookColor(old)).toBe(now);
  for (const c of SWATCHES) expect(lookColor(c)).toBe(c);
});

it('recolors a song and changes nothing else; a second time there is nothing to do', () => {
  const p = structuredClone(demoProject()) as Project;
  p.tracks[0].color = '#e0a44a'; p.patterns[0].color = '#4f8ef7'; p.inserts[1].color = '#5fbf8a';
  const q = structuredClone(p); const r = applyAll(q, matchColorOps(p));
  const strip = (x: Project) => JSON.parse(JSON.stringify(x, (k, v) => (k === 'color' || k === 'rev' ? undefined : v)));
  expect(strip(r)).toEqual(strip(p));
  expect(r.tracks[0].color).toBe('#e0a3da');
  expect(matchColorOps(r)).toEqual([]);
});
