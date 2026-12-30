// The add-effect picker: Suggested follows the insert's sound and the user's habits, search finds our
// effects by the names of the plugins they stand in for (with typos), and presets are one search away.
import { engine, expect, pollEngine, test } from './fixtures';
import type { Page } from '@playwright/test';

const ins = (id: number) => (s: Awaited<ReturnType<typeof engine>>) => s.project.inserts.find(m => m.id === id)!;
const open = async (app: Page, id: number) => {
  await app.locator(`.strip[data-ins="${id}"] .nmrow`).click();
  await app.getByText('Add effect', { exact: true }).click();
  const search = app.getByPlaceholder('Search effects, presets and plugins');
  await expect(search).toBeFocused();
  return search;
};
const lastFx = async (app: Page, id: number) => ins(id)(await engine(app)).fx.at(-1)!;

test.describe('Effect picker', () => {
  test('Suggested reads the insert: vocals get Pitch Correct first, Alt+1 adds it', async ({ app }) => {
    const n0 = ins(6)(await engine(app)).fx.length;
    await open(app, 6);
    const sug = app.locator('.fxp-s');
    await expect(app.locator('.fxp-h').first()).toContainText('Suggested · vocals');
    await expect(sug.first()).toContainText('Pitch Correct');
    await app.keyboard.press('Alt+1');
    await pollEngine(app, s => ins(6)(s).fx.length).toBe(n0 + 1);
    expect((await lastFx(app, 6)).type).toBe('tune');
  });

  test('a plugin name people know, misspelt, finds our stand-in first', async ({ app }) => {
    const search = await open(app, 1);
    await search.fill('grosbit');
    await expect(app.locator('.fxp-row').first()).toContainText('Warp');
    await search.press('Enter');
    await pollEngine(app, s => ins(1)(s).fx.at(-1)?.type).toBe('warp');
  });

  test('a maker lists the plugins you own first, then our stand-ins', async ({ app }) => {
    const search = await open(app, 1);
    await search.fill('fabfilter');
    const rows = app.locator('.fxp-row');
    await expect(rows.nth(0)).toContainText('FabFilter');
    await expect(rows.nth(1)).toContainText('FabFilter');
    await expect(rows.nth(2)).not.toContainText('FabFilter');
    await expect(rows.filter({ hasText: 'Parametric EQ' })).toHaveCount(1);
  });

  test('a preset is found by its name and added with it', async ({ app }) => {
    const search = await open(app, 1);
    await search.fill('snare no bleed');
    await expect(app.locator('.fxp-row').first()).toContainText('Snare — no bleed');
    await search.press('Enter');
    await pollEngine(app, s => ins(1)(s).fx.at(-1)?.type).toBe('gate');
    expect((await lastFx(app, 1)).preset).toBeGreaterThan(0);
  });

  test('what you keep adding to drums is suggested on other drums', async ({ app }) => {
    for (let i = 0; i < 2; i++) {
      const search = await open(app, 1);
      await search.fill('ott');
      await expect(app.locator('.fxp-row').first()).toContainText('OTT');
      await search.press('Enter');
      await pollEngine(app, s => ins(1)(s).fx.filter(f => f.plugin?.name === 'OTT').length).toBe(i + 1);
    }
    await app.keyboard.press('Escape');
    await open(app, 2); // "Hats": drums too
    await expect(app.locator('.fxp-s').filter({ hasText: 'OTT' })).toContainText('used 2× on drums');
  });

  test('Alt+P pins the highlighted plugin, also an LV2 one whose URI holds a #', async ({ app }) => {
    const search = await open(app, 3);
    await search.fill('x42');
    await expect(app.locator('.fxp-row').first()).toContainText('x42-dpl');
    await app.keyboard.press('Alt+P');
    await expect(app.locator('.fxp-row').first().locator('.fxp-pin')).toBeVisible();
    await search.fill('');
    await expect(app.locator('.fxp-s').first()).toContainText('x42-dpl');
    await expect(app.locator('.fxp-s').first()).toContainText('pinned');
    // and off again
    await app.keyboard.press('Alt+P');
    await expect(app.locator('.fxp-s').filter({ hasText: 'x42-dpl' })).toHaveCount(0);
  });

  test('Shift+Enter opens the presets of the highlighted effect', async ({ app }) => {
    await open(app, 1);
    await app.keyboard.press('Shift+Enter');
    await expect(app.locator('.fxp-pi.focus')).toHaveCount(1);
    await app.keyboard.press('ArrowDown');
    const n0 = ins(1)(await engine(app)).fx.length;
    await app.keyboard.press('Enter');
    await pollEngine(app, s => ins(1)(s).fx.length).toBe(n0 + 1);
    expect((await lastFx(app, 1)).preset).toBe(1);
  });

  test('right-click pins an effect to Suggested; arrows and Enter add what is focused', async ({ app }) => {
    await open(app, 3);
    await app.locator('.fxp-li').filter({ hasText: 'Chorus' }).click({ button: 'right' });
    await app.keyboard.press('Escape');
    await open(app, 3);
    await expect(app.locator('.fxp-s').first()).toContainText('Chorus');
    await expect(app.locator('.fxp-s').first()).toContainText('pinned');
    // from the first suggestion, down lands in the list below; Enter adds that one
    await app.keyboard.press('ArrowDown');
    const name = (await app.locator('.fxp-li.focus').innerText()).trim();
    const n0 = ins(3)(await engine(app)).fx.length;
    await app.keyboard.press('Enter');
    await pollEngine(app, s => ins(3)(s).fx.length).toBe(n0 + 1);
    await expect(app.locator(`[data-fxwin="${(await lastFx(app, 3)).id}"]`)).toContainText(name.split(' ')[0], { ignoreCase: true });
  });
});
