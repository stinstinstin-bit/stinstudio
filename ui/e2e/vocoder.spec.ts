// Vocoder: found in the picker by product aliases ("vocodex"), opens on Classic 24-Band,
// drags Formant × Tilt directly on the spectrum display, switches presets (including LPC),
// exposes Sidechain picker when switched to Sidechain mode, and reveals Advanced controls.
import { engine, expect, MOD, pollEngine, test } from './fixtures';

const ins = (id: number) => (s: Awaited<ReturnType<typeof engine>>) => s.project.inserts.find(m => m.id === id)!;

test('add Vocoder from picker, drag spectrum, switch engine/preset, toggle Advanced', async ({ app }) => {
  await app.locator('.strip[data-ins="1"] .nmrow').click();
  const n0 = ins(1)(await engine(app)).fx.length;
  await app.getByText('Add effect', { exact: true }).click();
  const search = app.getByPlaceholder('Search effects, presets and plugins');
  await search.fill('vocodex');
  await search.press('Enter');
  await pollEngine(app, s => ins(1)(s).fx.length).toBe(n0 + 1);
  const added = ins(1)(await engine(app)).fx[n0];
  expect(added.type).toBe('vocoder');
  expect(added.preset).toBe(0);

  const win = app.locator(`[data-fxwin="${added.id}"]`);
  await expect(win).toBeVisible();
  await expect(win.getByText('Carrier', { exact: true }).first()).toBeVisible();
  await expect(win.getByText('Formants', { exact: true })).toBeVisible();

  // Drag inside the live spectrum plot: right and up increases Formant and Tilt
  const cv = win.locator('canvas').first();
  const box = (await cv.boundingBox())!;
  await app.mouse.move(box.x + box.width * 0.5, box.y + box.height * 0.5);
  await app.mouse.down();
  await app.mouse.move(box.x + box.width * 0.78, box.y + box.height * 0.25, { steps: 5 });
  await app.mouse.up();
  await pollEngine(app, s => ins(1)(s).fx[n0].params.formant).toBeGreaterThan(4);
  await pollEngine(app, s => ins(1)(s).fx[n0].params.tilt).toBeGreaterThan(25);

  // Double-click resets Formant and Tilt to 0
  await app.mouse.dblclick(box.x + box.width * 0.5, box.y + box.height * 0.5);
  await pollEngine(app, s => ins(1)(s).fx[n0].params.formant).toBe(0);
  await pollEngine(app, s => ins(1)(s).fx[n0].params.tilt).toBe(0);

  // Play so the 24-band spectrum animates live
  // (the window covers the transport)
  await app.locator('.patsong').getByRole('button', { name: 'Song', exact: true }).dispatchEvent('click');
  await app.locator('[data-act="play"]').dispatchEvent('click');
  await pollEngine(app, s => s.transport.playing).toBe(true);
  if (process.env.VOCODER_SHOT) {
    await app.waitForTimeout(800);
    await win.screenshot({ path: process.env.VOCODER_SHOT });
  } else {
    const clock = app.locator('.clock[role="button"]');
    const at0 = await clock.textContent();
    await expect.poll(async () => await clock.textContent()).not.toBe(at0);
  }
  await app.locator('[data-act="play"]').dispatchEvent('click');

  // Switch to Sidechain carrier mode: sidechain insert picker appears
  await win.getByRole('button', { name: 'Sidechain', exact: true }).click();
  await pollEngine(app, s => ins(1)(s).fx[n0].params.source).toBe(1);
  await expect(win.locator('[data-sidechain]')).toBeVisible();

  // Step through presets to Glottal Talkbox (LPC engine)
  await win.locator('.presetbar .arrow').last().click(); // Daft Robot
  await pollEngine(app, s => ins(1)(s).fx[n0].preset).toBe(1);
  await win.locator('.presetbar .arrow').last().click(); // Choir Pad
  await win.locator('.presetbar .arrow').last().click(); // Glottal Talkbox (LPC)
  await pollEngine(app, s => ins(1)(s).fx[n0].preset).toBe(3);
  await pollEngine(app, s => ins(1)(s).fx[n0].params.engine).toBe(1);
  await expect(win.getByRole('button', { name: /LPC Order/ })).toBeVisible();

  // Expand Advanced: Filterbank-only envelope controls disappear in the LPC preset.
  await win.locator('.advbtn').click();
  await expect(win.getByText('Conditioning', { exact: true })).toBeVisible();
  await expect(win.locator('.knob .lab').filter({ hasText: /^Attack$|^Release$/ })).toHaveCount(0);
  if (process.env.VOCODER_SHOT_ADV) {
    await win.screenshot({ path: process.env.VOCODER_SHOT_ADV });
  }
});


test('spectrum drag records both automation lanes without changing static params', async ({ app }) => {
  await app.locator('.strip[data-ins="1"] .nmrow').click();
  const n = ins(1)(await engine(app)).fx.length;
  await app.getByText('Add effect', { exact: true }).click();
  const search = app.getByPlaceholder('Search effects, presets and plugins');
  await search.fill('vocoder');
  await search.press('Enter');
  await pollEngine(app, s => ins(1)(s).fx.length).toBe(n + 1);
  const added = ins(1)(await engine(app)).fx[n];
  const win = app.locator(`[data-fxwin="${added.id}"]`);
  await win.locator('.advbtn').click();
  await expect(win.locator('.knob .lab').filter({ hasText: /^Attack$|^Release$/ })).toHaveCount(2);
  const box = (await win.locator('canvas').first().boundingBox())!;
  await app.evaluate(async () => {
    const m = (window as unknown as { __waveMock: import('../src/api/mock').MockBackend }).__waveMock;
    await m.transportSet({ recAudio: false, recNotes: false, recAutomation: true, rec: true, countIn: false });
    await m.transportPlay(0);
  });
  await pollEngine(app, s => s.transport.playing && s.transport.rec).toBe(true);
  await app.mouse.move(box.x + box.width * 0.4, box.y + box.height * 0.60);
  await app.mouse.down();
  await app.mouse.move(box.x + box.width * 0.80, box.y + box.height * 0.25, { steps: 6 });
  await app.mouse.up();
  await pollEngine(app, s => (s.project.automations ?? []).flatMap(a =>
    a.target.kind === 'fx' && a.target.fxId === added.id ? [a.target.param] : []).sort()).toEqual(['formant', 'tilt']);
  await pollEngine(app, s => [ins(1)(s).fx[n].params.formant, ins(1)(s).fx[n].params.tilt]).toEqual([added.params.formant, added.params.tilt]);
  await app.evaluate(() => (window as unknown as { __waveMock: import('../src/api/mock').MockBackend }).__waveMock.transportStop());
  await app.keyboard.press(`${MOD}+z`);
  await pollEngine(app, s => (s.project.automations ?? []).filter(a => a.target.kind === 'fx' && a.target.fxId === added.id).length).toBe(0);

});

test('keeps vocoder controls inside their sections on a narrow window', async ({ app }) => {
  await app.setViewportSize({ width: 680, height: 900 });
  await app.locator('.strip[data-ins="1"] .nmrow').click();
  const n = ins(1)(await engine(app)).fx.length;
  await app.getByText('Add effect', { exact: true }).click();
  const search = app.getByPlaceholder('Search effects, presets and plugins');
  await search.fill('vocoder');
  await search.press('Enter');
  await pollEngine(app, s => ins(1)(s).fx.length).toBe(n + 1);
  const added = ins(1)(await engine(app)).fx[n];
  const win = app.locator(`[data-fxwin="${added.id}"]`);
  await expect(win.getByText('Formants', { exact: true })).toBeVisible();
  expect(await win.locator('.fxsec').evaluateAll(sections => sections.every(section => {
    const right = section.getBoundingClientRect().right;
    return Array.from(section.querySelectorAll('.knob, .seg2, .fxdd')).every(el => el.getBoundingClientRect().right <= right + 1);
  }))).toBe(true);
});
