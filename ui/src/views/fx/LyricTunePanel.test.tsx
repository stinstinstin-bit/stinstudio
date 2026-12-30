// @vitest-environment jsdom
import { cleanup, fireEvent, render } from '@solidjs/testing-library';
import { afterEach, expect, it } from 'vitest';
import type { MockBackend } from '../../api/mock';
import { getBackend } from '../../api/backend';
import { newFx } from '../../lib/presets';
import { syncEngine } from '../../test/engine';
import { settle } from '../../test/settle';
import * as store from '../../state/store';
import * as edit from '../../state/edit';
import * as A from '../../state/actions';
import { U } from '../../state/ui';
import { LyricTunePanel, nextNoteMasks, pitchReading, targetState, tuningMask } from './LyricTunePanel';

afterEach(() => { cleanup(); A.closeMusicAnalysis(); });

it('rotates the scale into absolute classes and never removes the last valid target', () => {
  const mask = tuningMask({ 'tune.key': 10, 'tune.scale': 3 }, 0, 1); // A natural minor
  expect(mask & (1 << 9)).not.toBe(0);
  expect(mask & (1 << 10)).toBe(0);
  expect(targetState(10, mask, 0, 0)).toBe('outside');
  expect(nextNoteMasks(10, mask, 0, 0)).toBeNull();
  const c = 1 << 9;
  expect(nextNoteMasks(9, c, 0, c)).toEqual({ removed: 0, through: 0 });
  expect(nextNoteMasks(9, mask, 0, c)).toEqual({ removed: c, through: 0 });
  expect(nextNoteMasks(9, mask, c, 0)).toEqual({ removed: 0, through: 0 });
});

it('formats only native voiced meter slots and respects reference pitch', () => {
  expect(pitchReading([0, 0, 0, 0, 0, 0]).target).toBe('—');
  expect(pitchReading([425, 432, 432, 0.94, -28, 28], 432)).toEqual({
    input: 'A4', target: 'A4', output: 'A4', confidence: 94, correction: '+28¢', targetPC: 9,
  });
});

it('cycles a real effect parameter atomically and opens the targeted key analysis', async () => {
  const mock = (await getBackend()) as MockBackend;
  store.setS('catalog', await mock.fxCatalog());
  await mock.projectOpen();
  await syncEngine(mock, store, edit);
  const f = newFx(store.S.catalog!, 6100, 'lyric', 128);
  f.params = { ...f.params, mode: 0, 'tune.key': 1, 'tune.scale': 2 };
  await mock.applyOps([{ op: 'putFx', insertId: store.S.project.inserts[1].id, fx: f }]);
  await syncEngine(mock, store, edit);
  const current = () => store.findFx(f.id)!.f;
  const result = render(() => <LyricTunePanel fx={current()} />);
  settle();
  const c = () => result.getByRole('button', { name: /^C:/ });
  expect(c().getAttribute('aria-label')).toBe('C: target');
  fireEvent.click(c());
  await syncEngine(mock, store, edit); settle();
  expect(current().params['tune.through']).toBe(1);
  expect(c().getAttribute('aria-label')).toBe('C: through');
  fireEvent.click(c());
  await syncEngine(mock, store, edit); settle();
  expect(current().params['tune.removed']).toBe(1);
  expect(current().params['tune.through']).toBe(0);
  expect(c().getAttribute('aria-label')).toBe('C: removed');
  fireEvent.click(result.getByRole('button', { name: 'reset' }));
  await syncEngine(mock, store, edit); settle();
  expect(current().params['tune.removed']).toBe(0);
  fireEvent.click(result.getByRole('button', { name: 'detect key' }));
  expect(U.musicWin?.fxId).toBe(f.id);
});
