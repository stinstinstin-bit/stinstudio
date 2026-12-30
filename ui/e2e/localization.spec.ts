import { expect, test } from './fixtures';

for (const [language, name, label] of [['de', 'Deutsch', 'Sprache'], ['ru', 'Русский', 'Язык']]) {
  for (const width of [960, 1600]) {
    test(`${name} fits the settings and menus at ${width}px and survives a restart`, async ({ app }, testInfo) => {
      await app.setViewportSize({ width, height: width === 960 ? 600 : 900 });
      await app.getByRole('menuitem', { name: 'File', exact: true }).click();
      await app.getByRole('menuitem', { name: 'Settings…', exact: true }).click();
      const dialog = app.locator('.setdlg');
      await dialog.getByRole('tab', { name: 'General' }).click();
      await dialog.getByRole('combobox', { name: 'Language' }).click();
      await app.getByRole('listbox').getByRole('option', { name, exact: true }).click();
      await expect(app.locator('html')).toHaveAttribute('lang', language);
      await expect(dialog.getByRole('combobox', { name: label, exact: true })).toHaveValue(language);
      await app.evaluate(() => document.fonts.ready.then(() => undefined));

      if (width === 960) await dialog.screenshot({ path: testInfo.outputPath('settings.png') });
      const tabs = dialog.getByRole('tab');
      for (const tab of await tabs.all()) {
        await tab.click();
        await expect(dialog.getByRole('tabpanel')).toHaveAccessibleName(await tab.getAttribute('aria-label') ?? '');
        const clipped = await dialog.locator('.setpane, .lab, .setphtx, [role=tab], button, select').evaluateAll(elements => {
          const context = document.createElement('canvas').getContext('2d')!;
          return elements.filter(el => {
            if (!(el instanceof HTMLElement) || !el.clientWidth) return false;
            if (el instanceof HTMLSelectElement) {
              const style = getComputedStyle(el);
              context.font = style.font;
              const text = el.selectedOptions[0]?.text ?? '';
              const room = el.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
              return context.measureText(text).width > room + 1;
            }
            return el.scrollWidth > el.clientWidth + 1 || (el.tagName === 'BUTTON' && el.scrollHeight > el.clientHeight + 1);
          }).map(el => el instanceof HTMLSelectElement ? el.selectedOptions[0]?.text : el.textContent?.trim().slice(0, 60));
        });
        expect.soft(clipped, await tab.getAttribute('aria-label') ?? '').toEqual([]);
      }
      await dialog.locator('.setx').click();
      const menus = app.getByRole('menubar').getByRole('menuitem');
      for (const menu of await menus.all()) {
        await menu.click();
        const items = app.locator('.menu:visible .mi');
        await expect(items.first()).toBeVisible();
        const clippedMenu = await items.evaluateAll(rows => rows.filter(row => {
          const box = row.getBoundingClientRect();
          return row.scrollWidth > row.clientWidth + 1 || box.left < -1 || box.right > innerWidth + 1;
        }).map(row => row.textContent));
        expect.soft(clippedMenu).toEqual([]);
        await app.keyboard.press('Escape');
      }
      await app.keyboard.press('Control+Shift+r');
      const exportButton = app.locator('.exfoot button.primary');
      await expect(exportButton).toBeVisible();
      const clippedExport = await app.locator('.exbody button, .exfoot button').evaluateAll(buttons =>
        buttons.filter(b => b.clientWidth && (b.scrollWidth > b.clientWidth + 1 || b.scrollHeight > b.clientHeight + 1)).map(b => b.textContent));
      expect.soft(clippedExport).toEqual([]);
      if (width === 960) await app.getByRole('dialog').screenshot({ path: testInfo.outputPath('export.png') });
      await app.reload({ waitUntil: 'domcontentloaded' });
      await expect(app.locator('html')).toHaveAttribute('lang', language);
      await expect(menus.first()).toBeVisible();

      for (const [key, selector] of [['F6', '.rackwin'], ['F7', '.rollwin']]) {
        await app.keyboard.press(key);
        const editor = app.locator(selector);
        await expect(editor).toBeVisible();
        const clippedButtons = await editor.locator('button').evaluateAll(buttons => buttons
          .filter(b => b.clientWidth > 0 && b.textContent?.trim() && b.scrollWidth > b.clientWidth + 1)
          .map(b => b.textContent?.trim()));
        expect.soft(clippedButtons, selector).toEqual([]);
        await app.keyboard.press(key);
      }
    });
  }
}
