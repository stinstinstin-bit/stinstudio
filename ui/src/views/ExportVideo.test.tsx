// The video export's own dialog: its settings (layout, resolution, frame rate, style, quality,
// container, cover art) reach `exportVideo`, the audio export dialog stays untouched, and the
// footer names the container the export writes.
import { fireEvent, render } from '@solidjs/testing-library';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { ExportVideoResult } from '../api/types';
import type { MockBackend } from '../api/mock';

let mock: MockBackend;
let store: typeof import('../state/store');
let ui: typeof import('../state/ui');
const { settle } = await import('../test/settle');

beforeEach(async () => {
  localStorage.removeItem('wave.exportVideo');
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  ui = await import('../state/ui');
  if (!store.S.catalog) {
    store.setS('catalog', await mock.fxCatalog());
    await mock.importAudio({ paths: ['C:/Music/Vocal take.wav'], track: 0, beat: 0 });
  }
  const { syncEngine } = await import('../test/engine');
  const edit = await import('../state/edit');
  await syncEngine(mock, store, edit);
  ui.setU({ videoExportOpen: false });
  const { ExportVideo } = await import('./ExportVideo');
  render(() => <ExportVideo />);
  settle();
});

const open = async () => {
  ui.setU('videoExportOpen', true);
  await vi.waitFor(() => expect(document.querySelector('.exdlg')).toBeTruthy());
};
const button = (label: string) => [...document.querySelectorAll('button')].find(b => b.textContent?.trim() === label) as HTMLButtonElement;

describe('ExportVideo dialog', () => {
  it('shows every setting group and names a WebM by default', async () => {
    await open();
    for (const label of ['16:9', '9:16', '1080', '720', '30', '60', 'Lilac', 'Pink', 'Orchid', 'Mono', 'WebM', 'MP4', 'Cover art…']) {
      expect(button(label), label).toBeTruthy();
    }
    expect(button('Smaller file')).toBeTruthy();
    expect(document.querySelector('.exfile')?.textContent).toMatch(/\.webm$/);
    // the audio dialog's range/tail labels are reused; its quality slider is not here
    expect(document.querySelector('.exq')).toBeNull();
  });

  it('sends the chosen layout, resolution, frame rate, style, quality and container', async () => {
    await open();
    fireEvent.click(button('9:16'));
    fireEvent.click(button('720'));
    fireEvent.click(button('60'));
    fireEvent.click(button('Pink'));
    fireEvent.click(button('MP4'));
    fireEvent.click(button('Best quality'));
    const spy = vi.spyOn(mock, 'exportVideo');
    fireEvent.click(button('Export…'));
    await vi.waitFor(() => expect(spy).toHaveBeenCalled());
    expect(spy.mock.calls[0][0]).toMatchObject({
      portrait: true, resolution: 720, fps: 60, accent: 'emerald', quality: 'high', container: 'mp4', coverArt: undefined,
    });
    await vi.waitFor(() => expect(ui.U.videoExportOpen).toBe(false), { timeout: 5_000 });
    spy.mockRestore();
  });

  it('defaults to a balanced 1080p 30 fps WebM', async () => {
    await open();
    const spy = vi.spyOn(mock, 'exportVideo');
    fireEvent.click(button('Export…'));
    await vi.waitFor(() => expect(spy).toHaveBeenCalled());
    expect(spy.mock.calls[0][0]).toMatchObject({ portrait: false, resolution: 1080, fps: 30, accent: 'blue', quality: 'balanced', container: 'webm' });
    await vi.waitFor(() => expect(ui.U.videoExportOpen).toBe(false), { timeout: 5_000 });
    spy.mockRestore();
  });

  it('names the cover art the picker returned', async () => {
    await open();
    fireEvent.click(button('Cover art…'));
    await vi.waitFor(() => expect(document.body.textContent).toMatch(/cover\.jpg/));
    // clearing it removes the name again
    fireEvent.click(document.querySelector('button[aria-label="Remove cover art"]')!);
    expect(document.body.textContent).not.toMatch(/cover\.jpg/);
  });

  it('keeps its settings for the next export', async () => {
    await open();
    fireEvent.click(button('MP4'));
    ui.setU('videoExportOpen', false);
    settle();
    ui.setU('videoExportOpen', true);
    await vi.waitFor(() => expect(button('MP4')).toBeTruthy());
    expect(document.querySelector('.exfile')?.textContent).toMatch(/\.mp4$/);
  });
});

describe('ExportVideo dialog: overlapping exports', () => {
  it("an earlier export's late completion cannot clobber a newer one", async () => {
    const { cancelVideoExportOrClose } = await import('../state/actions');
    await open();
    // export #1 parks in flight
    let finishFirst: (v: ExportVideoResult) => void = () => {};
    const spy = vi.spyOn(mock, 'exportVideo');
    spy.mockImplementationOnce(() => new Promise(resolve => { finishFirst = resolve; }));
    fireEvent.click(button('Export…'));
    await vi.waitFor(() => expect(spy).toHaveBeenCalledTimes(1));
    expect(ui.U.videoExportBusy).toBe(true);

    // Escape closes the dialog (aborting), the user reopens and starts export #2
    cancelVideoExportOrClose();
    expect(ui.U.videoExportOpen).toBe(false);
    ui.setU('videoExportOpen', true);
    await vi.waitFor(() => expect(button('Export…')).toBeTruthy());
    spy.mockRestore(); // export #2 runs the normal mock flow
    fireEvent.click(button('Export…'));
    await vi.waitFor(() => expect(ui.U.videoExportBusy).toBe(true));
    expect(ui.U.videoExportOpen).toBe(true);

    // export #1 finishes late: the new dialog must stay open and busy
    finishFirst({ cancelled: true });
    await new Promise(r => setTimeout(r, 20));
    expect(ui.U.videoExportBusy).toBe(true);
    expect(ui.U.videoExportOpen).toBe(true);

    // export #2 finishes normally: everything winds down
    await vi.waitFor(() => expect(ui.U.videoExportOpen).toBe(false), { timeout: 5_000 });
    expect(ui.U.videoExportBusy).toBe(false);
  });
});
