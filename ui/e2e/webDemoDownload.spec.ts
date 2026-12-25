import { expect, test } from '@playwright/test';

test('a full browser demo links to the desktop download before the app starts', async ({ page }) => {
  await page.routeWebSocket('**/demo-test-ws', socket => {
    socket.send(JSON.stringify({ event: 'busy', payload: 4 }));
  });
  await page.goto('/?engine=ws://localhost:1487/demo-test-ws');
  await expect(page.getByText('The browser demo is full right now', { exact: false })).toBeVisible();
  const download = page.getByRole('link', { name: 'download StinStudio', exact: true });
  await expect(download).toBeVisible();
  await expect(download).toHaveAttribute('href', 'https://github.com/stinstinstin-bit/stinstudio/releases/latest');
});
