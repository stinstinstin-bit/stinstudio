// Hover help: every control says what it does and when to use it. These tests list the ones that
// do not. To see the list: STIN_HELP_LIST=/path/to/file.txt pnpm --dir ui exec vitest run src/helpCoverage.test.ts
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import type { ParamDef } from './api/types';
import { mockCatalog } from './api/mockData';
import { SYNTH_CATALOG } from './api/synthCatalog';
import { en } from './i18n/en';
import { en as help } from './i18n/help';
import { paramHelpKey } from './lib/paramHelp';
import { auditHelp } from './test/helpAudit';

/** Buttons and fields still without help. Lower it when you add some; it must never grow. */
const MISSING = 6;

/** Every effect's and instrument's rows. Keystone's are only in the engine, so they are read from its source. */
function rows(): Record<string, string[]> {
  const cat = mockCatalog(), ids = (p: ParamDef[]) => p.map(x => x.id);
  const keystone = readFileSync(join(__dirname, '../../crates/engine/src/dsp/suite/keystone/params.rs'), 'utf8');
  return {
    ...Object.fromEntries(Object.entries(cat.types).map(([k, v]) => [k, ids(v.params)])),
    vertex: ids(cat.vertex!.params), chop: ids(cat.chop!.params), pulse: ids(cat.pulse!.params), grove: ids(cat.grove!.params),
    synth: SYNTH_CATALOG.sections.flatMap(s => ids(s.params)),
    keystoneInst: [...keystone.matchAll(/^\s+(?:pick|knob|toggle|slot)\("(\w+)"/gm)].map(m => m[1]),
  };
}

describe('hover help', () => {
  const all = rows(), audit = auditHelp(__dirname);
  const bare = Object.entries(all).flatMap(([kind, ids]) => ids.filter(id => !paramHelpKey(kind, id)).map(id => `${kind} ${id}`));

  it('reads the controls it checks', () => {
    expect(all.keystoneInst.length).toBeGreaterThan(70);
    expect(Object.values(all).flat().length).toBeGreaterThan(6000);
    expect(audit.total).toBeGreaterThan(900);
    if (process.env.STIN_HELP_LIST) writeFileSync(process.env.STIN_HELP_LIST, [
      `${Object.values(all).flat().length} effect and instrument controls, ${bare.length} without help`, ...bare,
      `${audit.total} buttons, fields and knobs in the views, ${audit.gaps.length} without help`,
      ...audit.gaps.map(g => `${g.file}:${g.line} [${g.why === 'none' ? 'nothing' : 'only its name'}] ${g.what}`)].join('\n'));
  });

  it('every effect and instrument control has help', () => { expect(bare).toEqual([]); });

  it('no new button or field comes without help', () => {
    expect(audit.gaps.length, audit.gaps.map(g => `${g.file}:${g.line} ${g.what}`).join('\n')).toBeLessThanOrEqual(MISSING);
  });

  it('every pattern names a text that exists, and every text is used', () => {
    const used = new Set(Object.entries(all).flatMap(([kind, ids]) => ids.map(id => paramHelpKey(kind, id)).filter(Boolean) as string[]));
    for (const k of used) expect(Object.hasOwn(en, k), k).toBe(true);
    expect(Object.keys(help).filter(k => k.startsWith('h.') && !used.has(k))).toEqual([]);
  });

  it('keeps help to one or two short sentences', () => {
    for (const [k, v] of Object.entries(help)) if (k.startsWith('h.')) {
      expect(v.length, k).toBeLessThanOrEqual(140);
      expect(v.match(/[.!?](?=\s|$)/g)?.length ?? 0, k).toBeLessThanOrEqual(3);
    }
  });
});
