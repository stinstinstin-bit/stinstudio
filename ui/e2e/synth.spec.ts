import { engine, expect, pollEngine, test } from './fixtures';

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

  // A draggable modulation target accepts the drop and commits a real matrix route;
  // a non-destination must not consume the event or create a phantom route.
  const channel = (await engine(app)).project.channels!.filter(c => c.kind === 'synth').at(-1)!;
  const target = syn.locator('.syn-kwrap.modulatable').first();
  await expect(target).toBeVisible();
  const drop = (el: Element) => {
    const transfer = new DataTransfer(); transfer.setData('text/plain', '1');
    const over = new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: transfer });
    const event = new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: transfer });
    return [!el.dispatchEvent(over), !el.dispatchEvent(event)];
  };
  const nonTarget = syn.locator('.syn-kwrap:not(.modulatable)').first();
  await expect(nonTarget).toBeVisible();
  // The window-level file-drop guard can prevent a browser default independently,
  // but a non-destination must leave the actual synth matrix untouched.
  expect((await nonTarget.evaluate(drop))[0]).toBe(false);
  await app.evaluate(async path => (await import(/* @vite-ignore */ path)).settled(), '/src/state/edit.ts');
  const unchanged = (await engine(app)).project.channels!.find(c => c.id === channel.id);
  expect(unchanged).toEqual(channel);
  expect(await target.evaluate(drop)).toEqual([true, true]);
  await pollEngine(app, s => {
    const c = s.project.channels!.find(x => x.id === channel.id);
    if (c?.kind !== 'synth') return false;
    const p = c.synth.params;
    return Array.from({length: 8}, (_,i)=>i+1).some(i => p[`m${i}_src`]===1 && p[`m${i}_amt`]===25);
  }).toBe(true);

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
