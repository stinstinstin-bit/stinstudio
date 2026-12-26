// @vitest-environment jsdom
// "StinStudio closed unexpectedly": the plugin the crash points at heads the dialog with a choice of
// separate process (its default), keep or block; the other plugins that were loaded fold away. The
// choices apply together with the answer to the project, a failed one keeps the dialog up with its
// error, and Not now applies nothing and opens nothing.
import { cleanup, fireEvent, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTask, settle } from '../test/settle';
import { t } from '../lib/i18n';
import type { PluginCrashSuspect } from '../api/types';
import type { MockBackend } from '../api/mock';

const suspect = (over: Partial<PluginCrashSuspect> = {}): PluginCrashSuspect =>
  ({ format: 'vst3', cid: 'angry-cid', name: 'Angry synth', path: 'C:/Plugins/Angry.vst3', ...over });
const culprit = (over: Partial<PluginCrashSuspect> = {}) =>
  suspect({ cause: { certain: false, what: 'access violation', thread: 'audio' }, ...over });
const bystander = suspect({ cid: 'calm-cid', name: 'Calm reverb', path: 'C:/Plugins/Calm.vst3' });
const SONG = 'C:/Music/Song.synkopa';

let mock: MockBackend;
let view: typeof import('./PluginCrash');

const show = async (suspects: PluginCrashSuspect[], opening: string | null = null) => {
  vi.spyOn(mock, 'pluginCrashSuspects').mockResolvedValue(suspects);
  vi.spyOn(mock, 'openingCrash').mockResolvedValue(opening);
  const spies = {
    dismiss: vi.spyOn(mock, 'openingCrashDismiss'),
    opened: vi.spyOn(mock, 'projectOpen').mockResolvedValue({ cancelled: true } as never),
    block: vi.spyOn(mock, 'pluginBlock').mockResolvedValue(),
    isolate: vi.spyOn(mock, 'pluginIsolation').mockResolvedValue(undefined as never),
  };
  render(() => view.PluginCrash());
  await vi.waitFor(() => { expect(dlg()).not.toBeNull(); }, { timeout: 5000, interval: 25 });
  return spies;
};
const btnOf = (text: string) => [...document.querySelectorAll('button')].find(b => b.textContent?.trim() === text || (!!b.querySelector('.crashmore-arrow') && b.textContent!.endsWith(text)));
const dlg = () => document.querySelector('.crashdlg');
const cards = () => [...document.querySelectorAll('.crashcard')];
const radio = (card: Element, key: 'isolate' | 'keep' | 'block') =>
  [...card.querySelectorAll('[role="radio"]')].find(b => b.textContent === t(`d.crash.${key}`)) as HTMLButtonElement;
const until = (f: () => void) => vi.waitFor(() => { settle(); f(); }, { timeout: 5000, interval: 25 });

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  view = await import('./PluginCrash');
});

afterEach(async () => {
  cleanup();
  vi.restoreAllMocks();
  await nextTask();
});

describe('shortPath', () => {
  it('keeps the last three parts of a long path', () => {
    expect(view.shortPath('D:\\Producer\\VST2\\Analog Lab V\\x64\\Analog Lab V.vst3')).toBe('…\\Analog Lab V\\x64\\Analog Lab V.vst3');
    expect(view.shortPath('C:/Plugins/Angry.vst3')).toBe('C:/Plugins/Angry.vst3');
  });
});

describe('crash dialog', () => {
  it('with no suspects and no project, nothing is shown', async () => {
    vi.spyOn(mock, 'pluginCrashSuspects').mockResolvedValue([]);
    vi.spyOn(mock, 'openingCrash').mockResolvedValue(null);
    render(() => view.PluginCrash());
    await nextTask(); settle();
    expect(dlg()).toBeNull();
  });

  it('the likely cause names the title, defaults to a separate process, and keeps jargon in its tooltip', async () => {
    await show([culprit(), bystander]);
    expect(dlg()!.querySelector('.crashdlg-title')!.textContent).toBe(t('d.crash.titleLikely', { name: 'Angry synth' }));
    const [card] = cards();
    expect(cards().length).toBe(1); // the bystander is folded away
    expect(radio(card, 'isolate').getAttribute('aria-checked')).toBe('true');
    expect(card.querySelector('.crashcard-cause')!.getAttribute('title')).toContain('access violation');
    expect(dlg()!.textContent).not.toContain('access violation');
    fireEvent.click(btnOf(t('d.crash.others', { n: 1 }))!);
    await until(() => expect(cards().length).toBe(2));
    expect(radio(cards()[1], 'keep').getAttribute('aria-checked')).toBe('true');
  });

  it('without a known cause the loaded plugins are listed, each kept as is', async () => {
    await show([suspect(), bystander]);
    expect(dlg()!.querySelector('.crashdlg-title')!.textContent).toBe(t('d.crash.title'));
    expect(cards().length).toBe(2);
    expect(cards().every(c => radio(c, 'keep').getAttribute('aria-checked') === 'true')).toBe(true);
    expect(btnOf(t('d.pcrash.dismiss'))).toBeTruthy(); // nothing to apply
  });

  it('Apply runs each choice once: isolate the cause, block the one chosen, leave the rest', async () => {
    const third = suspect({ cid: 'third', name: 'Third', path: 'C:/Plugins/Third.vst3' });
    const s = await show([culprit(), bystander, third]);
    fireEvent.click(btnOf(t('d.crash.others', { n: 2 }))!);
    await until(() => expect(cards().length).toBe(3));
    fireEvent.click(radio(cards()[1], 'block'));
    fireEvent.click(btnOf(t('d.crash.apply'))!);
    await until(() => expect(dlg()).toBeNull());
    expect(s.isolate).toHaveBeenCalledTimes(1);
    expect(s.block).toHaveBeenCalledTimes(1);
    expect(s.block).toHaveBeenCalledWith('vst3', 'C:/Plugins/Calm.vst3');
    expect(s.opened).not.toHaveBeenCalled();
  });

  it('a failed choice surfaces its error and keeps the dialog up', async () => {
    const s = await show([suspect()]);
    s.block.mockRejectedValue(new Error('the plugin file is locked'));
    fireEvent.click(radio(cards()[0], 'block'));
    fireEvent.click(btnOf(t('d.crash.apply'))!);
    await until(() => expect(document.querySelector('[role="alert"]')).toBeTruthy());
    expect(document.querySelector('[role="alert"]')!.textContent).toContain('the plugin file is locked');
    expect(dlg()).not.toBeNull();
  });

  it('Not now applies nothing', async () => {
    const s = await show([culprit()]);
    fireEvent.click(btnOf(t('d.ocrash.later'))!);
    await settle();
    expect(dlg()).toBeNull();
    expect(s.isolate).not.toHaveBeenCalled();
    expect(s.block).not.toHaveBeenCalled();
  });
});

describe('a project that closed StinStudio while it was opening', () => {
  it('with no suspect, Open without plugins is the main answer and holds every plugin', async () => {
    const s = await show([], SONG);
    expect(dlg()!.textContent).toContain('Song');
    const primary = dlg()!.querySelector('.smallbtn.primary')!;
    expect(primary.textContent).toBe(t('d.ocrash.safe'));
    fireEvent.click(primary);
    await until(() => expect(s.opened).toHaveBeenCalled());
    expect(s.opened.mock.calls[0][0]).toBe(SONG);
    expect(s.opened.mock.calls[0][3]).toBe(true);
    expect(s.dismiss).toHaveBeenCalled();
    expect(dlg()).toBeNull();
  });

  it('with the cause in a separate process, Open Song opens it with plugins after isolating it', async () => {
    const s = await show([culprit()], SONG);
    expect(dlg()!.querySelector('.crashdlg-sub')!.textContent).toBe(t('d.crash.whileOpening', { name: 'Song' }));
    const primary = dlg()!.querySelector('.smallbtn.primary')!;
    expect(primary.textContent).toBe(t('d.crash.open', { name: 'Song' }));
    fireEvent.click(primary);
    await until(() => expect(s.opened).toHaveBeenCalled());
    expect(s.isolate).toHaveBeenCalledTimes(1);
    expect(s.isolate.mock.invocationCallOrder[0]).toBeLessThan(s.opened.mock.invocationCallOrder[0]);
    expect(s.opened.mock.calls[0][3]).toBeFalsy();
  });

  it('keeping the cause as is makes Open without plugins the main answer again', async () => {
    await show([culprit()], SONG);
    fireEvent.click(radio(cards()[0], 'keep'));
    await until(() => expect(dlg()!.querySelector('.smallbtn.primary')!.textContent).toBe(t('d.ocrash.safe')));
    expect(btnOf(t('d.ocrash.normal'))).toBeTruthy();
  });

  it('Not now opens nothing and answers the offer', async () => {
    const s = await show([], SONG);
    fireEvent.click(btnOf(t('d.ocrash.later'))!);
    await settle();
    expect(s.opened).not.toHaveBeenCalled();
    expect(s.dismiss).toHaveBeenCalled();
    expect(dlg()).toBeNull();
  });
});

describe('the crash report', () => {
  it('Copy crash report puts the engine report in the clipboard', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    vi.spyOn(mock, 'crashReport').mockResolvedValue('- Crash: access violation\n');
    await show([culprit()]);
    await until(() => expect(btnOf(t('d.crash.copy'))).toBeTruthy());
    fireEvent.click(btnOf(t('d.crash.copy'))!);
    await until(() => expect(writeText).toHaveBeenCalledWith('- Crash: access violation\n'));
  });

  it('Report on GitHub opens a new issue titled after the plugin, with the report in its body', async () => {
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: vi.fn().mockResolvedValue(undefined) }, configurable: true });
    vi.spyOn(mock, 'crashReport').mockResolvedValue('REPORT');
    const issue = vi.spyOn(mock, 'openNewIssue');
    await show([culprit()], SONG);
    await until(() => expect(btnOf(t('d.crash.report'))).toBeTruthy());
    fireEvent.click(btnOf(t('d.crash.report'))!);
    await until(() => expect(issue).toHaveBeenCalled());
    const [title, body, fallback] = issue.mock.calls[0];
    expect(title).toBe('Crash: Angry synth (access violation)');
    expect(body).toContain('REPORT');
    expect(fallback).not.toContain('REPORT');
    expect(dlg()).not.toBeNull(); // the user still answers the dialog
  });

  it('without a report there is nothing to copy or send', async () => {
    vi.spyOn(mock, 'crashReport').mockResolvedValue(null);
    await show([], SONG);
    await settle();
    expect(btnOf(t('d.crash.report'))).toBeUndefined();
  });
});

describe('review fixes', () => {
  it('instances of one plugin merge into one card that keeps the cause', () => {
    const merged = view.mergeSuspects([suspect(), bystander, culprit()]);
    expect(merged.length).toBe(2);
    expect(merged[0].cause?.what).toBe('access violation');
    expect(merged[1].name).toBe('Calm reverb');
  });

  it('a plugin loaded in two slots is one card, defaulting to a separate process', async () => {
    await show([culprit(), suspect(), bystander]);
    expect(cards().length).toBe(1);
    expect(radio(cards()[0], 'isolate').getAttribute('aria-checked')).toBe('true');
    expect(btnOf(t('d.crash.others', { n: 1 }))).toBeTruthy();
  });

  it('Block does not make opening with plugins the main answer (saved slots still load it)', async () => {
    await show([culprit()], SONG);
    fireEvent.click(radio(cards()[0], 'block'));
    await until(() => expect(dlg()!.querySelector('.smallbtn.primary')!.textContent).toBe(t('d.ocrash.safe')));
  });

  it('a choice saved before a later one failed stays shown as done', async () => {
    const other = suspect({ cid: 'other', name: 'Other', path: 'C:/Plugins/Other.vst3' });
    const s = await show([culprit(), other]);
    s.block.mockRejectedValue(new Error('locked'));
    fireEvent.click(btnOf(t('d.crash.others', { n: 1 }))!);
    await until(() => expect(cards().length).toBe(2));
    fireEvent.click(radio(cards()[1], 'block'));
    fireEvent.click(btnOf(t('d.crash.apply'))!);
    await until(() => expect(document.querySelector('[role="alert"]')).toBeTruthy());
    const first = cards()[0];
    expect(radio(first, 'isolate').getAttribute('aria-checked')).toBe('true');
    expect(radio(first, 'isolate').disabled).toBe(true);
    expect(first.querySelector('.crashcard-hint')!.textContent).toBe(t('d.pcrash.isolated', { name: 'Angry synth' }));
    // a retry applies only what is left
    s.block.mockResolvedValue();
    fireEvent.click(btnOf(t('d.crash.apply'))!);
    await until(() => expect(dlg()).toBeNull());
    expect(s.isolate).toHaveBeenCalledTimes(1);
  });

  it('each choice group is one Tab stop and arrow keys move the choice', async () => {
    await show([culprit()]);
    const group = cards()[0].querySelector('[role="radiogroup"]')!;
    expect([...group.querySelectorAll('[role="radio"]')].map(b => (b as HTMLElement).tabIndex)).toEqual([0, -1, -1]);
    fireEvent.keyDown(group, { key: 'ArrowRight' });
    await until(() => expect(radio(cards()[0], 'keep').getAttribute('aria-checked')).toBe('true'));
    fireEvent.keyDown(group, { key: 'ArrowLeft' });
    fireEvent.keyDown(group, { key: 'ArrowLeft' });
    await until(() => expect(radio(cards()[0], 'block').getAttribute('aria-checked')).toBe('true'));
  });
});
