import { expect, test } from './fixtures';

test('a sample folder browses as a tree of its sub-folders', async ({ app }, testInfo) => {
  const browser = app.locator('.browser');
  await browser.getByRole('button', { name: 'Library', exact: true }).click();
  // the standard library out of the way, so the folder's rows are on screen
  await browser.locator('.bhead.tog').filter({ hasText: 'Standard library' }).click();
  const folder = browser.locator('.folder').first();
  await folder.click();
  await expect(folder).toHaveAttribute('aria-expanded', 'true');
  const list = folder.locator('xpath=following-sibling::div[contains(@class,"flist")][1]');
  const heads = list.locator('.grow');
  // a header per folder level, in name order, sub-folders before a folder's own files
  await expect(heads.locator('.nm')).toHaveText(['Drums', 'Kicks', 'Snares', 'Acoustic', 'Electronic', 'Loops', 'Drums']);
  // counts include everything below: Drums = 2 kicks + 4 snares
  await expect(heads.locator('.cnt')).toHaveText(['6', '2', '4', '2', '2', '2', '2']);
  // deeper levels sit further right; the loose files come last, directly in the folder
  const pad = (i: number) => heads.nth(i).evaluate(el => parseFloat(getComputedStyle(el).paddingLeft));
  expect(await pad(1)).toBeGreaterThan(await pad(0));
  expect(await pad(3)).toBeGreaterThan(await pad(2));
  expect(await heads.nth(3).getAttribute('title')).toContain(['Drums', 'Snares', 'Acoustic'].join(String.fromCharCode(92)));
  await expect(list.locator('.fitem .nm').last()).toHaveText('fx_loop');
  await browser.screenshot({ path: testInfo.outputPath('library-tree.png') });

  // closing a folder hides everything inside it, sub-folders included
  await heads.first().click();
  await expect(heads.locator('.nm')).toHaveText(['Drums', 'Loops', 'Drums']);
  await expect(list.locator('.fitem .nm').filter({ hasText: 'Snare Room' })).toHaveCount(0);

  // a search opens the tree to what it finds
  await browser.getByRole('textbox', { name: 'Search samples' }).fill('909');
  await expect(list.locator('.grow .nm')).toHaveText(['Drums', 'Snares', 'Electronic']);
  await expect(list.locator('.fitem .nm')).toHaveText(['Snare 909']);
});
