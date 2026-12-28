import { expect, test } from './fixtures';

test('Synth 2.0 opens with ~2:1 proportions, new controls, presets, and tabs', async ({ app }) => {
  await app.setViewportSize({ width: 1440, height: 900 });
  await app.keyboard.press('F6');
  await app.getByText('Channel', { exact: true }).last().click();
  await app.locator('.menu').getByText('Synthesizer', { exact: true }).first().hover();
  await app.locator('.menu').getByText('Empty synth', { exact: true }).first().click();

  const win = app.locator('.chanwin').last();
  await expect(win).toBeVisible();

  const box = (await win.boundingBox())!;
  expect(box.width).toBeGreaterThanOrEqual(980);
  expect(box.width / box.height).toBeGreaterThan(1.5);

  const syn = win.locator('.syn');
  await expect(syn).toBeVisible();
  await expect(syn.locator('.syn-mchip')).toHaveCount(8);

  // Preset browser includes Textures category and new expressive presets
  await syn.locator('.syn-preset').click();
  await expect(syn.getByText('Textures').first()).toBeVisible();
  await syn.getByText('Keys', { exact: true }).first().click();
  await syn.getByText('Felt Tines', { exact: true }).first().click();
  await syn.getByRole('button', { name: 'Done' }).click();
  await expect(syn.locator('.syn-preset')).toContainText('Felt Tines');

  // Capture screenshot of OSC tab if requested via env var
  if (process.env.CAPTURE_SYNTH_SHOTS) {
    await win.screenshot({ path: '/opt/cursor/artifacts/synth-2-0-osc.png' });
  }

  // Switch between AMP/MOD env and LFO 1/LFO 2 mini-tabs
  await syn.locator('.syn-mini-tabs').nth(0).getByText('MOD', { exact: true }).click();
  await syn.locator('.syn-mini-tabs').nth(1).getByText('2', { exact: true }).click();

  // Check MOD tab
  await syn.locator('.syn-tabs button').nth(1).click();
  await expect(syn.locator('.syn-mgrid')).toBeVisible();
  if (process.env.CAPTURE_SYNTH_SHOTS) {
    await win.screenshot({ path: '/opt/cursor/artifacts/synth-2-0-mod.png' });
  }

  // Check FX tab
  await syn.locator('.syn-tabs button').nth(2).click();
  await expect(syn.locator('.syn-grid.fx')).toBeVisible();
  await expect(syn.locator('.syn-grid.fx')).toContainText('Dimension');
  await expect(syn.locator('.syn-grid.fx')).toContainText('Air');
  if (process.env.CAPTURE_SYNTH_SHOTS) {
    await win.screenshot({ path: '/opt/cursor/artifacts/synth-2-0-fx.png' });
  }
});
