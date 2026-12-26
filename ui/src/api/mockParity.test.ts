// Replay the engine's fixtures through MockBackend.applyOps, including revision and undo.
// The mock builds its initial project from `window.__waveFixture` (the perf harness hook);
// node has no window, so it is stubbed per test.
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import fixture from '../lib/__fixtures__/ops.json';
import { close } from '../lib/closeCompare';
import { projectEq } from '../lib/projectEq';
import { MockBackend } from './mock';
import type { Op, Project } from './types';

type Row = { name: string; base: string; ops: Op[]; result: Project | null; error: string | null };
const bases = fixture.bases as unknown as Record<string, Project>;
const rows = fixture.cases as unknown as Row[];

beforeAll(() => {
  vi.stubGlobal('window', {});
});

// each backend runs a 60 Hz frame clock; release it as soon as its case ends so neither
// the timers nor the project states accumulate across the suite
const created: MockBackend[] = [];
afterEach(() => {
  for (const be of created.splice(0)) be.dispose();
});

function withBase(key: string): MockBackend {
  vi.stubGlobal('window', { __waveFixture: structuredClone(bases[key]) });
  const be = new MockBackend();
  created.push(be);
  return be;
}

/** A fixture with the explicit-default shapes the engine never writes (an old project, or a
 * hand-fed perf fixture): `stretch: 1` on a clip and no `key` field at all. */
function withRawDefaults(): MockBackend {
  const raw = structuredClone(bases.main);
  raw.clips[1].stretch = 1;
  delete (raw as { key?: number | null }).key;
  vi.stubGlobal('window', { __waveFixture: raw });
  const be = new MockBackend();
  created.push(be);
  return be;
}

describe('MockBackend parity with the engine (ops.json)', () => {
  it('keeps the fixture broad across operation kinds, accepts and rejections', () => {
    const kinds = new Set(rows.flatMap(r => r.ops.map(o => o.op)));
    expect(kinds.size).toBe(42);
    expect(rows.filter(r => r.error).length).toBeGreaterThanOrEqual(50);
    expect(rows.filter(r => !r.error).length).toBeGreaterThanOrEqual(30);
  });

  it('variations replace the range like the engine (engine tests/variation.rs) and touch no comp', async () => {
    const be = withBase('main'), c = bases.main.clips.find(x => x.kind === 'audio' && x.len >= 4)!;
    await expect(be.sketchVarySource('s', c.id, c.start, c.start + 0.001)).rejects.toThrow('0.1 and 60');
    await expect(be.sketchVarySource('s', c.id, c.start - 1, c.start + 1)).rejects.toThrow('inside the clip');
    const auto = bases.main.clips.find(x => x.kind === 'auto');
    if (auto) await expect(be.sketchVarySource('s', auto.id, auto.start, auto.start + 1)).rejects.toThrow('pattern clip');
    await expect(be.sketchVary('s', '', {model:'', device:''})).rejects.toThrow('Choose a clip range');
    const from = c.start + 1, to = c.start + 2;
    await be.sketchVarySource('s', c.id, from, to);
    await expect(be.sketchVary('s', '', {model:'', device:'GPU'})).rejects.toThrow('unavailable');
    expect((await be.sketchVary('s', '', {model:'', device:''})).index).toBe(1);
    await expect(be.sketchVaryReplace('s', 0)).rejects.toThrow('Choose a variation');
    const { clipId } = await be.sketchVaryReplace('s', 1);
    const st = (await be.getState()).project;
    const lane = st.clips.filter(x => x.track === c.track && x.start >= c.start - 1e-9 && x.start < c.start + c.len).sort((x, y) => x.start - y.start);
    expect(lane.map(x => [x.start, x.len, x.kind])).toEqual([[c.start, 1, 'audio'], [from, 1, 'audio'], [to, c.len - 2, 'audio']]);
    expect(lane[0].id).toBe(c.id);
    expect(lane[1].id).toBe(clipId);
    expect(lane[2].offset).toBeCloseTo(c.offset + 2);
    expect(st.comps).toEqual(bases.main.comps);
    await be.undo();
    expect((await be.getState()).project.clips).toEqual(bases.main.clips);
    // a clip changed since the takes were made refuses the replace and drops them
    await be.sketchVarySource('s', c.id, from, to);
    await be.sketchVary('s', '', {model:'', device:''});
    await be.applyOps([{op:'putClips',clips:[{...c, start: c.start + 0.5}]}]);
    await expect(be.sketchVaryReplace('s', 1)).rejects.toThrow('changed since');
    await expect(be.sketchVaryReplace('s', 1)).rejects.toThrow('Choose a clip range');
    // so does a tempo change (the engine compares the tempo map)
    const now = (await be.getState()).project.clips.find(x => x.id === c.id)!;
    await be.sketchVarySource('s', c.id, now.start + 1, now.start + 2);
    await be.sketchVary('s', '', {model:'', device:''});
    await be.applyOps([{op:'setBpm', bpm: bases.main.bpm + 10}]);
    await expect(be.sketchVaryReplace('s', 1)).rejects.toThrow('changed since');
  });
  it('a variation refuses an edited pattern and copies clip automation to the part after the range', async () => {
    const be = withBase('main'), pc = bases.main.clips.find(x => x.kind === 'pat' && x.len >= 2)!;
    await be.sketchVarySource('p', pc.id, pc.start, pc.start + 1);
    await be.sketchVary('p', '', {model:'', device:''});
    const pat = structuredClone(bases.main.patterns.find(x => x.id === pc.ref)!);
    pat.notes[0] = { ...pat.notes[0], step: pat.notes[0].step + 1 };
    await be.applyOps([{op:'putPattern', pattern: pat}]);
    await expect(be.sketchVaryReplace('p', 1)).rejects.toThrow('changed since');
    const c = bases.main.clips.find(x => x.kind === 'audio' && x.len >= 4)!;
    await be.applyOps([{op:'putAutomation', automation:{id: 99001, name:'g', color:'#fff', target:{kind:'clipGain', id: c.id}, points:[{t:0, v:0.3}]}},
      {op:'putClips', clips:[{...c, id: 99002, kind:'auto', ref: 99001, track: c.track === 0 ? 1 : 0, insert: undefined}]}]);
    await be.sketchVarySource('s', c.id, c.start + 1, c.start + 2);
    await be.sketchVary('s', '', {model:'', device:''});
    await be.sketchVaryReplace('s', 1);
    const st = (await be.getState()).project;
    const right = st.clips.find(x => x.track === c.track && Math.abs(x.start - (c.start + 2)) < 1e-9)!;
    const copy = st.automations!.find(a => a.target.kind === 'clipGain' && a.target.id === right.id)!;
    expect(copy).toBeTruthy();
    expect(st.clips.filter(x => x.kind === 'auto' && x.ref === copy.id)).toHaveLength(1);
  });
  it('a pattern range is replaced by audio, the pattern keeps playing around it', async () => {
    const be = withBase('main'), c = bases.main.clips.find(x => x.kind === 'pat' && x.len >= 2)!;
    await be.sketchVarySource('p', c.id, c.start + c.len / 2, c.start + c.len);
    await be.sketchVary('p', 'busier', {model:'', device:''});
    await be.sketchVaryReplace('p', 1);
    const lane = (await be.getState()).project.clips.filter(x => x.track === c.track && x.start >= c.start - 1e-9 && x.start < c.start + c.len).sort((x, y) => x.start - y.start);
    expect(lane.map(x => x.kind)).toEqual(['pat', 'audio']);
  });
  for (const row of rows) {
    it(`applyOps: ${row.name}`, async () => {
      const be = withBase(row.base);
      if (row.error) {
        let msg = '';
        try {
          await be.applyOps(row.ops);
        } catch (e) {
          msg = String(e).replace(/^Error: /, '');
        }
        expect(msg).toBe(row.error);
        const st = await be.getState();
        close(st.project, bases[row.base]);
        expect(st.revision).toBe(1);
        expect(st.canUndo).toBe(false);
        return;
      }
      const { revision } = await be.applyOps(row.ops);
      const st = await be.getState();
      expect(st.revision).toBe(revision);
      close(st.project, row.result);
      const changed = !projectEq(bases[row.base], row.result);
      expect(st.revision).toBe(changed ? 2 : 1);
      expect(st.canUndo).toBe(changed);
    });
  }

  it('a fixture carrying explicit defaults is normalized at the door, so identical re-puts stay no-ops', async () => {
    const be = withRawDefaults();
    // the clip re-put is byte-identical to what the engine stores (defaults dropped), and
    // clearing an absent key to null is what the engine already holds — both are no-ops
    const clip = structuredClone(bases.main.clips[1]);
    const r1 = await be.applyOps([{ op: 'putClips', clips: [clip] }]);
    expect(r1.revision).toBe(1);
    expect((await be.getState()).canUndo).toBe(false);
    const r2 = await be.applyOps([{ op: 'setKey', key: null, scale: bases.main.scale ?? 1 }]);
    expect(r2.revision).toBe(1);
    const st = await be.getState();
    expect(st.canUndo).toBe(false);
    expect(st.project.key ?? null).toBeNull();
  });

  it('rejects a dead automation target with the shared INVALID_TARGET prefix, like the engine', async () => {
    const be = withBase('main');
    const ops = [{
      op: 'putAutomation',
      automation: { id: 51, name: 'x', color: '#e0a44a', target: { kind: 'plugin', fxId: 903, paramId: 999 }, points: [] },
    }] as unknown as Op[];
    await expect(be.applyOps(ops)).rejects.toThrow(/^INVALID_TARGET: effect 903 has no plugin parameter 999 to automate$/);
    const st = await be.getState();
    expect(st.project.automations?.length ?? 0).toBe(bases.main.automations?.length ?? 0);
  });

  it('undo returns to the base project, redo reapplies', async () => {
    const be = withBase('main');
    await be.applyOps([{ op: 'setBpm', bpm: 140 }]);
    const afterUndo = await be.undo();
    expect(afterUndo.project.bpm).toBe(bases.main.bpm);
    expect(afterUndo.canRedo).toBe(true);
    const afterRedo = await be.redo();
    expect(afterRedo.project.bpm).toBe(140);
  });
});
