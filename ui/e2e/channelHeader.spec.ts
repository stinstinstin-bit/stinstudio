import { boxStays, centre, drag, expect, test } from './fixtures';

test('a Music Box window keeps its root-note knob inside the header, like pan and volume', async ({ app }) => {
  await app.keyboard.press('F6');
  await app.getByText('Channel', { exact: true }).last().click();
  await app.locator('.menu').getByText('Music Box').first().click();
  const head = app.locator('.chanwin').last().locator('.winhd').first();
  await expect(head.locator('.knob')).toHaveCount(3);
  // all three are the header's small knobs: none hangs under the title bar
  await expect(head.locator('.knob.hd')).toHaveCount(3);
  await expect(head.getByText('Root', { exact: true })).toBeVisible();
  const bar = (await head.boundingBox())!;
  for (const k of await head.locator('.knob').all()) {
    const b = (await k.boundingBox())!;
    expect(b.y).toBeGreaterThanOrEqual(bar.y);
    expect(b.y + b.height).toBeLessThanOrEqual(bar.y + bar.height);
  }
});

test('sampler header controls stay put while volume crosses digit counts and mute', async ({ app }, testInfo) => {
  await app.keyboard.press('F6');
  await app.locator('.rackwin').getByText('Kick', { exact: true }).first().click();
  const head = app.locator('.chanwin').last().locator('.winhd').first();
  const knobs = head.locator('.winstrip .knob.hd');
  await expect(knobs).toHaveCount(3);
  const dial = knobs.nth(1).locator('.dial');
  const value = knobs.nth(1).locator('.val');
  await dial.click({ modifiers: ['Alt'] });
  await expect(value).toHaveText('0.0 dB');
  const controls = await head.locator('.winstrip > *, .winstrip .dial').all();
  const initial = await Promise.all(controls.map(async el => (await el.boundingBox())!));
  const stable = async () => {
    for (let i = 0; i < controls.length; i++) await boxStays(controls[i], initial[i]);
  };
  const capture = (name: string) => head.screenshot({ path: testInfo.outputPath(`channel-header-${name}.png`) });
  await capture('unity');
  const from = await centre(dial);
  await drag(app, from, { x: from.x, y: from.y + 65 });
  await expect(value).toHaveText(/^-\d{2}\.\d dB$/);
  await stable();
  await capture('attenuated');
  await drag(app, from, { x: from.x, y: from.y + 150 });
  await expect(value).toHaveText('-∞ dB');
  await stable();
  await capture('mute');
  await dial.click({ modifiers: ['Alt'] });
  await expect(value).toHaveText('0.0 dB');
  await stable();
  await capture('reset');
});
