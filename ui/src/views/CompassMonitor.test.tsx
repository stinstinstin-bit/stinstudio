// @vitest-environment jsdom
// Exercise monitor buttons against explicit, acknowledged native-like status, not fabricated audio.
import { fireEvent, render } from '@solidjs/testing-library';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTask, settle } from '../test/settle';
import { t } from '../lib/i18n';
import type { CompassCmd } from '../api/backend';

let mock: Awaited<ReturnType<typeof import('../api/backend').getBackend>>;
let mode = 0;
let comp: typeof import('../state/compass');
let Controls: typeof import('./Compass').ReferenceMonitorControls;
beforeEach(async () => {
  vi.restoreAllMocks();
  mock = await (await import('../api/backend')).getBackend();
  comp = await import('../state/compass');
  ({ ReferenceMonitorControls: Controls } = await import('./Compass'));
  mode = 0;
  vi.spyOn(mock, 'pickAudioFile').mockResolvedValue('/tmp/reference.wav');
  vi.spyOn(mock, 'compass').mockImplementation(async (cmd: CompassCmd, args) => {
    if (cmd === 'compass_reference') return {comparison: {sections: [], energy: []}};
    if (cmd === 'compass_monitor_prepare') { mode = 1; return {targetLufs: -18, mixDb: -3, referenceDb: -6, seconds: 120}; }
    if (cmd === 'compass_monitor_select') { mode = Number(args.side); return {mode}; }
    if (cmd === 'compass_monitor_clear') { mode = 0; return {mode}; }
    return {mode};
  });
  await comp.loadReference(); settle();
});
const tick = () => vi.waitFor(async () => { await nextTask(); settle(); }, {timeout: 1000});

describe('Compass monitor controls', () => {
  it('prepares, switches using audio-acknowledged state, and exits on unmount', async () => {
    const view = render(() => <Controls />);
    fireEvent.click(view.getByText(t('c.compass.monitorEnable')));
    await vi.waitFor(() => expect(view.getByText(t('c.compass.monitorMix')).closest('button')!.getAttribute('aria-pressed')).toBe('true'));
    expect(view.getByText('-18.0 LUFS · 120 s')).toBeTruthy();
    fireEvent.click(view.getByText(t('c.compass.monitorRef')));
    await vi.waitFor(() => expect(view.getByText(t('c.compass.monitorRef')).closest('button')!.getAttribute('aria-pressed')).toBe('true'));
    expect(mock.compass).toHaveBeenCalledWith('compass_monitor_select', {side: 2});
    view.unmount(); await tick();
    expect(mode).toBe(0);
  });
  it('shows genuine failure instead of fake playback in the browser mock', async () => {
    vi.mocked(mock.compass).mockImplementation(async (cmd) => {
      if (cmd === 'compass_monitor_prepare') throw new Error('Audio engine unavailable');
      return {mode:0};
    });
    const view = render(() => <Controls />);
    fireEvent.click(view.getByText(t('c.compass.monitorEnable')));
    await vi.waitFor(() => expect(view.getByText('Audio engine unavailable')).toBeTruthy());
    expect(view.queryByText(t('c.compass.monitorMix'))).toBeNull();
    view.unmount();
  });
});
