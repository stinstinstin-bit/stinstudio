// "Separate process": a plugin the safety check refused runs in a process of its own instead of
// being loaded anyway; a stopped process leaves StinStudio running and its slot offers Reload.
import { engine, expect, pollEngine, test } from './fixtures';

type Mock = { __waveMock: { mockPluginStop(id: number): void } };
const ins = (id: number) => (s: Awaited<ReturnType<typeof engine>>) => s.project.inserts.find(m => m.id === id)!;

test('a crashing plugin runs in a separate process, stops there, and reloads', async ({ app }) => {
  await app.locator('.strip[data-ins="1"] .nmrow').click();
  const n0 = ins(1)(await engine(app)).fx.length;
  await app.getByText('Add effect', { exact: true }).click();
  const search = app.getByPlaceholder('Search effects, presets and plugins');
  await search.fill('Crashy Vinyl');
  await search.press('Enter');
  await pollEngine(app, s => ins(1)(s).fx.length).toBe(n0 + 1);
  const added = ins(1)(await engine(app)).fx[n0];
  expect(added.plugin?.name).toBe('Crashy Vinyl');

  // refused by the safety check (the chain says so); its window has the safe answer first, next to Load anyway
  const slot = app.locator('.slot').filter({ hasText: 'Crashy Vinyl' });
  await expect(slot).toContainText('crashed a check');
  await slot.click();
  const win = app.locator(`[data-fxwin="${added.id}"]`);
  await expect(win.getByText(/crashed in StinStudio's safety check/)).toBeVisible();
  await expect(win.getByRole('button', { name: 'Load anyway' })).toBeVisible();
  const toggle = win.getByRole('button', { name: 'Separate process', exact: true });
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await win.getByRole('button', { name: 'Run in a separate process' }).click();
  await pollEngine(app, s => s.fxErrors?.[added.id]).toBeUndefined();
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  await expect(win.getByRole('button', { name: 'Load anyway' })).toBeHidden();
  // its own window opens from there too
  await expect(win.getByRole('button', { name: /Show plugin window|Close plugin window/ })).toBeVisible();

  // its process stops: StinStudio keeps running, the slot says so and offers Reload
  await app.evaluate(id => (window as unknown as Mock).__waveMock.mockPluginStop(id), added.id);
  await expect(win.getByRole('alert')).toContainText('StinStudio kept running');
  await expect(slot).toContainText('stopped · reload in its window');
  await win.getByRole('button', { name: 'Reload' }).click();
  await pollEngine(app, s => s.fxErrors?.[added.id]).toBeUndefined();
  await expect(win.getByRole('button', { name: 'Reload' })).toBeHidden();

  // and back inside StinStudio: refused again, as before
  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await expect(win.getByRole('button', { name: 'Load anyway' })).toBeVisible();
});

test('the crash dialog offers a separate process for a plugin that was loaded when StinStudio died', async ({ page }) => {
  const suspect = { format: 'lv2', cid: 'urn:example:lv2:crashy-vinyl', name: 'Crashy Vinyl', path: '/usr/lib/lv2/crashy.lv2' };
  await page.addInitScript(s => { (window as unknown as { __waveCrashSuspects: unknown[] }).__waveCrashSuspects = [s]; localStorage.setItem('wave.theme', 'light'); }, suspect);
  await page.goto('/');
  const dialog = page.getByRole('dialog', { name: 'StinStudio closed unexpectedly' });
  await expect(dialog).toBeVisible();
  // a plugin that was only loaded is kept as is until the user picks otherwise
  await expect(dialog.getByRole('radio', { name: 'Keep as is' })).toHaveAttribute('aria-checked', 'true');
  await dialog.getByRole('radio', { name: 'Separate process' }).click();
  await dialog.getByRole('button', { name: 'Apply' }).click();
  await expect(dialog).toBeHidden();
  expect(await page.evaluate(s => (window as unknown as { __waveMock: { pluginIsolation(w: unknown): Promise<boolean> } }).__waveMock.pluginIsolation(s), suspect)).toBe(true);
});

test('the crash dialog names the plugin the crash happened in, first, with the separate process chosen', async ({ page }) => {
  const sine = { format: 'vst3', cid: 'SINE', name: 'SINE Player', path: '/Library/Audio/Plug-Ins/VST3/SINE Player.vst3' };
  const bbc = { format: 'vst3', cid: 'BBC', name: 'BBC Symphony Orchestra', path: '/Library/Audio/Plug-Ins/VST3/BBC Symphony Orchestra.vst3',
    cause: { certain: true, what: 'EXC_BAD_ACCESS (SIGSEGV)', thread: 'Work Thread 5' } };
  await page.addInitScript(s => { (window as unknown as { __waveCrashSuspects: unknown[] }).__waveCrashSuspects = s; localStorage.setItem('wave.theme', 'light'); }, [sine, bbc]);
  await page.goto('/');
  const dialog = page.getByRole('dialog', { name: 'BBC Symphony Orchestra crashed StinStudio' });
  await expect(dialog).toBeVisible();
  const cards = dialog.locator('.crashcard');
  await expect(cards).toHaveCount(1);
  await expect(cards.first()).toContainText('crashed');
  await expect(cards.first().locator('.crashcard-cause')).toHaveAttribute('title', 'EXC_BAD_ACCESS (SIGSEGV) · Thread: Work Thread 5.');
  await expect(cards.first().getByRole('radio', { name: 'Separate process' })).toHaveAttribute('aria-checked', 'true');
  // the plugin that was only loaded folds away, kept as is
  await dialog.getByRole('button', { name: 'Other loaded plugins (1)' }).click();
  await expect(cards).toHaveCount(2);
  await expect(cards.nth(1)).toContainText('SINE Player');
  await expect(cards.nth(1).getByRole('radio', { name: 'Keep as is' })).toHaveAttribute('aria-checked', 'true');
  await expect(dialog.getByRole('button', { name: 'Report on GitHub' })).toBeVisible();
});
