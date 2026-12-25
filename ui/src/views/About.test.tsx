// Help ▸ About StinStudio: the running version from the backend, its release date from the bundled
// CHANGELOG, the links, Copy version info, and the modal contract (Esc, focus, a press outside).
import { fireEvent, render, screen } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { MOCK_START } from '../api/mockUpdates';
import { t } from '../lib/i18n';
import { nextTask, settle } from '../test/settle';
import { About, closeAbout, openAbout } from './About';

let mock: MockBackend;

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  render(() => <About />);
});
afterEach(() => { closeAbout(); settle(); vi.restoreAllMocks(); });

const breathe = async () => { for (let i = 0; i < 3; i++) { await nextTask(); settle(); } };
const dialog = () => document.querySelector<HTMLElement>('.aboutdlg');
const open = async () => { openAbout(); await breathe(); };

describe('About StinStudio', () => {
  it('shows the running version, the date this version was released and the licence', async () => {
    await open();
    expect(dialog()).not.toBeNull();
    expect(screen.getByTestId('about-version').textContent).toBe(MOCK_START);
    // CHANGELOG.md: "## 0.9.2 — 2026-11-10"
    expect(dialog()!.textContent).toContain(t('a.about.released'));
    expect(dialog()!.textContent).toMatch(/10 Nov 2026/);
    expect(dialog()!.textContent).toContain('GNU AGPL-3.0');
  });

  it('says the version could not be read, without a release date, when the backend fails', async () => {
    vi.spyOn(mock, 'appInfo').mockRejectedValue(new Error('boom'));
    await open();
    expect(screen.getByTestId('about-version').textContent).toBe(t('a.about.unknown'));
    expect(dialog()!.textContent).not.toContain(t('a.about.released'));
  });

  it('omits the release date for a build the changelog does not list', async () => {
    vi.spyOn(mock, 'appInfo').mockResolvedValue({ version: '0.0.1-dev', seenVersion: null, autoUpdate: true, pluginEditors: true });
    await open();
    expect(screen.getByTestId('about-version').textContent).toBe('0.0.1-dev');
    expect(dialog()!.textContent).not.toContain(t('a.about.released'));
  });

  it('copies the version info for a bug report and says so on the button', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    await open();
    fireEvent.click(screen.getByRole('button', { name: t('a.about.copy') }));
    await breathe();
    expect(writeText).toHaveBeenCalledWith(expect.stringMatching(new RegExp(`^StinStudio ${MOCK_START.replace(/\./g, '\\.')} \\(released 2026-11-10\\)`)));
    expect(screen.getByRole('button', { name: t('a.about.copied') })).toBeTruthy();
  });

  it('opens the user guide, the release of this version and the source code', async () => {
    const docs = vi.spyOn(mock, 'openDocs').mockResolvedValue();
    const notes = vi.spyOn(mock, 'openReleasePage').mockResolvedValue();
    const openWindow = vi.spyOn(window, 'open').mockReturnValue(null);
    await open();
    fireEvent.click(screen.getByRole('button', { name: t('a.mn.docs') }));
    fireEvent.click(screen.getByRole('button', { name: t('a.about.notes') }));
    fireEvent.click(screen.getByRole('button', { name: t('a.about.source') }));
    expect(docs).toHaveBeenCalledOnce();
    expect(notes).toHaveBeenCalledWith(MOCK_START);
    expect(openWindow).toHaveBeenCalledExactlyOnceWith('https://github.com/stinstinstin-bit/stinstudio', '_blank', 'noopener');
  });

  it('says so when the source code page cannot be opened', async () => {
    vi.spyOn(mock, 'openSourceCode').mockRejectedValue(new Error('no browser'));
    const notice = await import('../state/notice');
    const said = vi.spyOn(notice, 'notify');
    await open();
    fireEvent.click(screen.getByRole('button', { name: t('a.about.source') }));
    await breathe();
    expect(said).toHaveBeenCalledWith(t('a.about.sourceFailed', { error: 'Error: no browser' }));
  });

  it('focuses Close, and Esc, Close, × and a press outside each close it', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout'] });
    openAbout(); settle();
    vi.runAllTimers();
    vi.useRealTimers();
    await breathe();
    const closeBtn = screen.getAllByRole('button', { name: t('a.tb.close') }).find(b => b.classList.contains('primary'))!;
    expect(document.activeElement).toBe(closeBtn);
    fireEvent.keyDown(closeBtn, { key: 'Escape' });
    settle();
    expect(dialog()).toBeNull();

    await open();
    fireEvent.click(screen.getAllByRole('button', { name: t('a.tb.close') }).find(b => b.classList.contains('primary'))!);
    settle();
    expect(dialog()).toBeNull();

    await open();
    fireEvent.click(screen.getAllByRole('button', { name: t('a.tb.close') }).find(b => !b.classList.contains('primary'))!);
    settle();
    expect(dialog()).toBeNull();

    await open();
    fireEvent.pointerDown(document.querySelector('.overlay')!);
    settle();
    expect(dialog()).toBeNull();
  });
});
