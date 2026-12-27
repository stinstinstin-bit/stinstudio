// Ask AI: the window shows the whole message, offers the AI apps that are installed, remembers the
// choice, and only offers the websites when neither app is there.
import { fireEvent, render, screen } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import * as notice from '../state/notice';
import { prefs, resetPrefs } from '../state/prefs';
import { nextTask, settle } from '../test/settle';
import { askAI, AskDialog, closeAsk } from './Ask';
import { setCommandMenus } from './Palette';

let mock: MockBackend;
const writeText = vi.fn();
const breathe = async () => { for (let i = 0; i < 4; i++) { await nextTask(); settle(); } };
const open = async (q?: string) => { askAI(q); await breathe(); };
const names = () => screen.getAllByRole('button').map(b => b.textContent).filter(x => x !== '×');
const whole = () => (document.querySelector('.askwhole') as HTMLTextAreaElement).value;

beforeEach(async () => {
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  mock.aiApps = { claude: true, chatgpt: true };
  writeText.mockReset().mockResolvedValue(undefined);
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
  setCommandMenus([['a.mn.file', () => [
    { t: 'item', label: 'Save', act: () => {} },
    { t: 'item', label: 'My secret song', act: () => {} },
  ]]]);
  render(() => <AskDialog />);
});
afterEach(() => { closeAsk(); settle(); vi.restoreAllMocks(); mock.aiApps = { claude: false, chatgpt: false }; resetPrefs(); setCommandMenus([]); });

describe('Ask AI', () => {
  it('shows exactly what is copied, without the names of songs in the menus', async () => {
    const sent = vi.spyOn(mock, 'openAsk');
    await open('How do I sidechain?');
    const shown = whole();
    expect(shown).toContain('MY QUESTION: How do I sidechain?');
    expect(shown).toContain('- File: Save');
    expect(shown).not.toContain('My secret song');
    expect(sent).not.toHaveBeenCalled();
    expect(names()).toEqual(['Copy and open Claude', 'Copy and open ChatGPT']);
    fireEvent.click(screen.getByRole('button', { name: 'Copy and open Claude' }));
    await breathe();
    expect(writeText).toHaveBeenCalledExactlyOnceWith(shown);
    expect(sent).toHaveBeenCalledExactlyOnceWith('claude', shown, false);
    expect(document.querySelector('.askdlg')).toBeNull();
  });

  it('says to paste in ChatGPT and offers it first the next time', async () => {
    const said = vi.spyOn(notice, 'notify');
    await open();
    fireEvent.click(screen.getByRole('button', { name: 'Copy and open ChatGPT' }));
    await breathe();
    expect(said).toHaveBeenCalledWith(expect.stringMatching(/In ChatGPT, press (Cmd|Ctrl)\+V/));
    expect(prefs().askApp).toBe('chatgpt');
    await open();
    expect(document.querySelector('.askdlg .primary')!.textContent).toBe('Copy and open ChatGPT');
  });

  it('offers only the app that is installed, whatever was chosen before', async () => {
    mock.aiApps = { claude: false, chatgpt: true };
    await open();
    expect(names()).toEqual(['Copy and open ChatGPT']);
  });

  it('offers the websites only when neither app is there, and opens one only when picked', async () => {
    mock.aiApps = { claude: false, chatgpt: false };
    const web = vi.spyOn(window, 'open').mockReturnValue(null);
    await open();
    expect(names()).toEqual(['Copy and open the Claude website', 'Copy and open the ChatGPT website']);
    expect(web).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Copy and open the Claude website' }));
    await breathe();
    expect(web).toHaveBeenCalledExactlyOnceWith('https://claude.ai/new', '_blank', 'noopener');
    expect(prefs().askApp).toBe('');
  });

  it('keeps the window open and opens nothing when the message cannot be copied', async () => {
    writeText.mockRejectedValue(new Error('denied'));
    const sent = vi.spyOn(mock, 'openAsk');
    await open();
    fireEvent.click(screen.getByRole('button', { name: 'Copy and open Claude' }));
    await breathe();
    expect(sent).not.toHaveBeenCalled();
    expect(document.querySelector('.askdlg')).not.toBeNull();
  });
});
