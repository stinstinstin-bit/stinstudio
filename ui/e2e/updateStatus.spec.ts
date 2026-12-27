// Issue #251 (#241 U6): a downloaded update shows as a row 2 switch on the right of the toolbar,
// beside Follow, and never takes the status line's room (it keeps its whole width for what the last action did). Not `fixtures.ts`' app: this start is not the first one, so there is
// no welcome and the automatic update check runs (the mock always finds a newer version).
import { expect, test, type Page } from '@playwright/test';
import { toolbarSettled, pickLight } from './fixtures';

async function boot(page: Page, size: { width: number; height: number }) {
  await page.setViewportSize(size);
  await page.addInitScript(() => { if (!sessionStorage.getItem('booted')) { localStorage.setItem('wave.mock.seen', '0.9.2'); sessionStorage.setItem('booted', '1'); } });
  await page.goto('/');
  await pickLight(page);
}

test('the update sits beside Follow and leaves the hint its room at each toolbar width', async ({ page }) => {
  const sizes = [{ width: 1920, height: 1080 }, { width: 1366, height: 768 }, { width: 1100, height: 700 }];
  await boot(page, sizes[0]);
  const update = page.getByRole('button', { name: 'Restart to update' });
  await expect(update).toBeVisible({ timeout: 30_000 });
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  for (const size of sizes) {
    await test.step(`${size.width} px`, async () => {
      await page.setViewportSize(size);
      await toolbarSettled(page);
      // in row 2's right group, not on the status line
      await expect(page.locator('.tbview').getByRole('button', { name: 'Restart to update' })).toBeVisible();
      await expect(page.locator('.tbstatus button')).toHaveCount(0);
      // the button is whole, on screen, and the bar did not grow past the window
      const b = (await update.boundingBox())!;
      expect(b.x + b.width).toBeLessThanOrEqual(size.width);
      expect(b.height).toBeGreaterThanOrEqual(20); // the row 2 switches' height
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      // ready is the call to action: filled with the theme's accent, unlike the neutral switches beside it
      const fill = await update.evaluate(e => getComputedStyle(e).backgroundColor);
      const accent = await page.evaluate(() => { const p = document.createElement('i'); p.style.color = 'var(--accent)'; document.body.append(p); const c = getComputedStyle(p).color; p.remove(); return c; });
      expect(fill).toBe(accent);
      expect(await page.locator('.tbview .follow').evaluate(e => getComputedStyle(e).backgroundColor)).toBe('rgba(0, 0, 0, 0)');
    });
  }
});

for (const theme of ['dark', 'light']) {
  test(`on the narrowest bar (${theme}) the ready update is a filled icon button with its name`, async ({ page }) => {
    await page.addInitScript(th => localStorage.setItem('wave.theme', th), theme);
    await boot(page, { width: 760, height: 600 });
    const update = page.getByRole('button', { name: 'Restart to update' });
    await expect(update).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('.toolbar')).toHaveClass(/(^| )f11( |$)/);
    await expect(update.locator('.lbl')).toBeHidden();
    expect(await update.evaluate(e => getComputedStyle(e).backgroundColor)).not.toBe('rgba(0, 0, 0, 0)');
    const b = (await update.boundingBox())!;
    expect(b.x + b.width).toBeLessThanOrEqual(760);
  });
}

test('Restart to update restarts into the new version and shows what is new', async ({ page }) => {
  await boot(page, { width: 1366, height: 768 });
  await page.getByRole('button', { name: 'Restart to update' }).click({ timeout: 30_000 });
  await expect(page.getByRole('dialog', { name: /What.s new/ })).toBeVisible({ timeout: 30_000 });
  await expect(page.getByRole('button', { name: 'Restart to update' })).toHaveCount(0);
});

test('a long readout (the demo project) has the whole status line', async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await page.goto('/');
  await pickLight(page);
  const welcome = page.getByRole('dialog', { name: 'Make your first beat' });
  await welcome.getByRole('button', { name: 'Open demo project' }).click();
  await expect(welcome).toBeHidden();
  const readout = page.locator('.tbstatus .readout');
  await expect(readout).toHaveText(/^Demo project/);
  await expect(readout).toHaveAttribute('title', /^Demo project/); // the full readout on hover
  await expect(page.locator('.toolbar .hinttxt')).toHaveCount(0);
  const line = (await page.locator('.tbstatus').boundingBox())!;
  const r = (await readout.boundingBox())!;
  expect(r.x + r.width).toBeGreaterThan(line.x + line.width * 0.9); // the readout fills the line
});

test('turning the Ask ChatGPT button off keeps the status line as wide', async ({ page }) => {
  await page.setViewportSize({ width: 1600, height: 900 });
  await page.goto('/');
  await pickLight(page);
  await page.getByRole('dialog', { name: 'Make your first beat' }).getByRole('button', { name: 'Open demo project' }).click();
  const line = page.locator('.tbstatus');
  await expect(page.getByRole('button', { name: 'Ask ChatGPT', exact: true })).toBeVisible();
  await expect(line.locator('.readout')).toHaveText(/^Demo project/);
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  await toolbarSettled(page);
  const on = (await line.boundingBox())!.width;
  await page.evaluate(async path => { const m = await import(/* @vite-ignore */ path); m.setPref('askButton', false); }, '/src/state/prefs.ts');
  await expect(page.getByRole('button', { name: 'Ask ChatGPT', exact: true })).toHaveCount(0); // gone for the mouse and screen readers
  await toolbarSettled(page);
  expect(Math.round((await line.boundingBox())!.width)).toBe(Math.round(on));
});
