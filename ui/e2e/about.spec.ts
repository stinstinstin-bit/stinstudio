// Help ▸ About StinStudio (#255): the version for a bug report without a trip to Settings.
import { expect, test } from './fixtures';

test('Help ▸ About StinStudio shows the version, copies it for a bug report and closes on Esc', async ({ app, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  const version = await app.evaluate(() => (window as unknown as { __waveMock: { appInfo(): Promise<{ version: string }> } }).__waveMock.appInfo().then(i => i.version));
  await app.getByRole('menuitem', { name: 'Help', exact: true }).click();
  await app.getByRole('menuitem', { name: 'About StinStudio', exact: true }).click();
  const about = app.getByRole('dialog', { name: 'About StinStudio' });
  await expect(about).toBeVisible();
  await expect(about.getByTestId('about-version')).toHaveText(version);
  await expect(about.getByRole('button', { name: 'Close', exact: true }).and(about.locator('.primary'))).toBeFocused();

  await about.getByRole('button', { name: 'Copy version info' }).click();
  await expect(about.getByRole('button', { name: 'Copied' })).toBeVisible();
  expect(await app.evaluate(() => navigator.clipboard.readText())).toMatch(new RegExp(`^StinStudio ${version.replace(/\./g, '\\.')}`));

  await app.keyboard.press('Escape');
  await expect(about).toBeHidden();
});
