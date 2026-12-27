import type { Page } from '@playwright/test';
import { expect, MOD, test } from './fixtures';

test.beforeEach(async ({ context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await context.route(/https:\/\/(chatgpt\.com|claude\.ai)\//, route => route.fulfill({ body: 'AI website' }));
});

const dialog = (app: Page) => app.getByRole('dialog', { name: 'Ask AI' });
const message = (app: Page) => dialog(app).getByLabel('The whole message, as it will be copied');

test('the toolbar, Help menu and F1 open the Ask AI window, which sends nothing by itself', async ({ app, context }) => {
  await app.setViewportSize({ width: 1366, height: 768 });
  const ways = [
    () => app.getByRole('button', { name: 'Ask AI', exact: true }).click(),
    async () => {
      await app.getByRole('menuitem', { name: 'Help', exact: true }).click();
      await app.getByRole('menuitem', { name: /^Ask AI/ }).click();
    },
    () => app.keyboard.press('F1'),
  ];
  for (const way of ways) {
    await way();
    await expect(message(app)).toHaveValue(/^I use StinStudio .*Start by asking what I’m trying to do\.$/s);
    await app.keyboard.press('Escape');
    await expect(dialog(app)).toHaveCount(0);
  }
  expect(context.pages()).toHaveLength(1);
});

test('a question in the command palette reaches the message; a browser has no apps, so it offers the websites', async ({ app, context }) => {
  const question = 'Jak dodać efekt & przestawić go w mikserze?';
  await app.keyboard.press(`${MOD}+k`);
  const input = app.getByRole('searchbox', { name: 'Find a command' });
  await input.fill(question);
  await input.press('Enter');
  const shown = await message(app).inputValue();
  expect(shown).toContain('Open on my screen now: Playlist.');
  expect(shown.endsWith(`MY QUESTION: ${question}`)).toBe(true);
  expect(shown).not.toMatch(/synkopa/i);
  const opened = context.waitForEvent('page');
  await dialog(app).getByRole('button', { name: 'Copy and open the Claude website' }).click();
  const tab = await opened;
  await tab.waitForURL('https://claude.ai/new');
  await tab.close();
  expect(await app.evaluate(() => navigator.clipboard.readText())).toBe(shown);
});
