// Actual Help host, existing Guide picker, and real view handoff in the UI store.
import { fireEvent, render, screen } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { syncEngine } from '../test/engine';
import type { MockBackend } from '../api/mock';
import { settle, nextTask } from '../test/settle';
import { closeFeatureTour, resetFeatureTour } from './FeatureTour';
import { U, setU } from '../state/ui';
import { S } from '../state/store';
import { openGuide, closeGuide, G } from '../state/guide';
import { t } from '../lib/i18n';
import { Help } from './Toolbar';
import { GuidePicker } from './Guide';

const box = () => document.querySelector<HTMLElement>('[data-feature-tour]');
const clickChapter = (id: string) => {
  fireEvent.click(box()!.querySelector<HTMLButtonElement>(`[data-tour-id="${id}"]`)!); settle();
};
beforeEach(async () => {
  const backend = await import('../api/backend');
  const mock = (await backend.getBackend()) as MockBackend;
  const store = await import('../state/store');
  const edit = await import('../state/edit');
  if (!S.catalog) store.setS('catalog', await mock.fxCatalog());
  await syncEngine(mock, store, edit);
  closeGuide();
  closeFeatureTour();
  resetFeatureTour();
  setU({ help: false, mixView: false, sessionView: false, pickOpen: false, exportOpen: false, settings: false, menu: null, midiMaps: false });
  render(() => <Help/>);
  settle();
}, 60_000);
afterEach(() => {
  closeFeatureTour(); closeGuide();
  setU({ help: false, exportOpen: false, settings: false, midiMaps: false, sessionView: false });
  settle();
});

describe('walkthrough in the studio', () => {
  it('opens from the existing shortcuts Help and reveals the real Browser without changing a project', () => {
    const revision = S.revision;
    const rec = S.transport.rec;
    setU('help', true); settle();
    expect(screen.getByRole('dialog', { name: t('a.tb.helpTitle') })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Feature walkthrough' })); settle();
    expect(U.help).toBe(false);
    expect(box()).not.toBeNull();
    clickChapter('sounds');
    fireEvent.click(screen.getByRole('button', { name: 'Show Browser' })); settle();
    expect(U.pickOpen).toBe(true);
    expect(box()).toBeNull();
    expect(S.revision).toBe(revision);
    expect(S.transport.rec).toBe(rec);
  });

  it('opens from guided start without ending the guided start or modifying its project', async () => {
    const revision = S.revision;
    openGuide(); settle();
    render(() => <GuidePicker/>);
    await nextTask(); settle();
    fireEvent.click(screen.getByRole('button', { name: 'Feature walkthrough' })); settle();
    expect(G.open).toBe(true);
    clickChapter('performance');
    expect(screen.queryByRole('button', { name: 'Show Session view' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Back to studio' })); settle();
    expect(G.open).toBe(true);
    expect(S.revision).toBe(revision);
    expect(box()).toBeNull();
  });
});
