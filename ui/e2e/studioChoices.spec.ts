import { expect, MOD, test } from './fixtures';

test('Hybrid mode shows its arrow, supports keyboard selection and regains focus', async ({ app }) => {
  await app.getByRole('button', { name: 'Channel rack' }).click();
  await app.locator('.rackwin .addch').click();
  await app.getByText('Collage', { exact: true }).first().hover();
  await app.getByText('Plain Collage (grand piano)', { exact: true }).click();
  const mode = app.locator('.hyb-voice select').first();
  await expect(mode).toBeVisible();
  await expect(mode).not.toHaveCSS('background-image', 'none');
  await mode.click();
  const list = app.locator('.menu.selpop');
  await expect(list.getByRole('option', { selected: true })).toHaveText('Poly');
  await app.keyboard.press('ArrowDown');
  await app.keyboard.press('Enter');
  await expect(mode).toHaveValue('1');
  await expect(mode).toBeFocused();
});

test('Warp grid opens the shared choice list and updates its value', async ({ app }) => {
  await app.locator('.strip[data-ins="1"] .nmrow').click();
  await app.getByText('Add effect', { exact: true }).click();
  const search = app.getByPlaceholder('Search effects, presets and plugins');
  await search.fill('warp');
  await search.press('Enter');
  const grid = app.locator('[data-warp-grid]');
  await grid.click();
  const list = app.locator('.menu.selpop');
  const other = list.getByRole('option', { selected: false }).first();
  const label = await other.innerText();
  await other.click();
  await expect(list).toBeHidden();
  await expect(grid).toContainText(label);
  await expect(grid).toBeFocused();
});

test('Mixer search result draws its stroked panel icon', async ({ app }) => {
  await app.keyboard.press(`${MOD}+k`);
  await app.getByRole('searchbox', { name: 'Find a command' }).fill('Mixer');
  const icon = app.locator('.cmd .gl svg').first();
  await expect(icon).toHaveAttribute('stroke', 'currentColor');
  await expect(icon).toHaveAttribute('fill', 'none');
  await expect(icon).toHaveAttribute('stroke-width', /[1-9]/);
});

test('LFO rate uses the studio choices and returns focus after keyboard selection', async ({ app }) => {
  await app.getByRole('button', { name: 'Channel rack' }).click();
  await app.locator('.crow .miniknob').nth(1).click({ button: 'right' });
  await app.getByText('Create LFO automation', { exact: false }).first().click();
  const rate = app.getByRole('combobox', { name: 'Rate' });
  await expect(rate).not.toHaveCSS('background-image', 'none');
  const initial = await rate.inputValue();
  await rate.click();
  await expect(app.locator('.menu.selpop')).toBeVisible();
  await app.keyboard.press('ArrowDown');
  await app.keyboard.press('Enter');
  await expect(rate).not.toHaveValue(initial);
  await expect(rate).toBeFocused();
});
