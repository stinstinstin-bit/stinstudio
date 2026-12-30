// Bloom: found in the picker by what people call this kind of effect, its window opens on the
// first preset with the macros and one section per stage, the tuning shows what "Song" resolved
// to, a macro and a preset change reach the engine, and the cloud's spray edge can be dragged.
import { engine, expect, pollEngine, test } from './fixtures';

const ins = (id: number) => (s: Awaited<ReturnType<typeof engine>>) => s.project.inserts.find(m => m.id === id)!;

test('add Bloom from the picker, move a macro, drag the spray, change preset', async ({ app }) => {
  await app.locator('.strip[data-ins="1"] .nmrow').click();
  const n0 = ins(1)(await engine(app)).fx.length;
  await app.getByText('Add effect', { exact: true }).click();
  const search = app.getByPlaceholder('Search effects, presets and plugins');
  // the name of a well-known granular plugin finds it
  await search.fill('portal');
  await search.press('Enter');
  await pollEngine(app, s => ins(1)(s).fx.length).toBe(n0 + 1);
  const added = ins(1)(await engine(app)).fx[n0];
  expect(added.type).toBe('bloom');
  expect(added.preset).toBe(0);

  const win = app.locator(`[data-fxwin="${added.id}"]`);
  await expect(win).toBeVisible();
  // one row per stage, each named; Song is the default tuning, and the row says what it resolved to
  for (const st of ['gmix', 'rmix', 'smix']) await expect(win.locator(`[data-stage="${st}"]`)).toBeVisible();
  await expect(win.locator('[data-param="rkey"]')).toContainText('Song');
  await expect(win.locator('[data-bloom-tuned]')).toContainText('Rings on:');

  // drag the spray edge in the cloud to the left: grains start further back
  const cv = win.locator('canvas').first();
  const box = (await cv.boundingBox())!;
  const before = ins(1)(await engine(app)).fx[n0].params.gspray;
  // the edge sits at x = cloud start + width · (1 − (spray + 15 ms) / 4 s)
  const cloudW = Math.round(box.width * 0.58) - 8;
  const edgeX = box.x + 8 + cloudW * (1 - (before + 0.015) / 4);
  await app.mouse.move(edgeX, box.y + box.height / 2);
  await app.mouse.down();
  await app.mouse.move(edgeX - cloudW * 0.25, box.y + box.height / 2, { steps: 6 });
  await app.mouse.up();
  await pollEngine(app, s => ins(1)(s).fx[n0].params.gspray).toBeGreaterThan(before + 0.5);

  // the macro pad: drag up and right = more Density and Motion, one gesture for both
  const pad = win.locator('[data-bloom-pad]');
  const pb = (await pad.boundingBox())!;
  await app.mouse.move(pb.x + pb.width / 2, pb.y + pb.height / 2);
  await app.mouse.down();
  await app.mouse.move(pb.x + pb.width * 0.8, pb.y + pb.height * 0.2, { steps: 5 });
  await app.mouse.up();
  await pollEngine(app, s => ins(1)(s).fx[n0].params.density).toBeGreaterThan(40);
  await pollEngine(app, s => ins(1)(s).fx[n0].params.motion).toBeGreaterThan(40);
  // and from the keyboard: ←/→ Motion, ↑/↓ Density
  const m0 = ins(1)(await engine(app)).fx[n0].params.motion, d0 = ins(1)(await engine(app)).fx[n0].params.density;
  await pad.focus();
  await app.keyboard.press('Shift+ArrowLeft');
  await app.keyboard.press('Shift+ArrowDown');
  await pollEngine(app, s => ins(1)(s).fx[n0].params.motion).toBeLessThan(m0 - 10);
  await pollEngine(app, s => ins(1)(s).fx[n0].params.density).toBeLessThan(d0 - 10);
  await expect(pad).toHaveAttribute('aria-valuetext', /Motion .* Density/);
  await expect(win.locator('.bl-field[data-param="gpan"]')).toBeVisible();

  // a scrub field: drag up = more (Spray)
  const size = win.locator(".bl-field[data-param=\"gspray\"]");
  const sb = (await size.boundingBox())!;
  const size0 = ins(1)(await engine(app)).fx[n0].params.gspray;
  await app.mouse.move(sb.x + sb.width / 2, sb.y + sb.height / 2);
  await app.mouse.down();
  await app.mouse.move(sb.x + sb.width / 2, sb.y - 40, { steps: 4 });
  await app.mouse.up();
  await pollEngine(app, s => ins(1)(s).fx[n0].params.gspray).toBeGreaterThan(size0);

  // the stage name switches it off and back on
  await win.locator('[data-stage="smix"]').click();
  await pollEngine(app, s => ins(1)(s).fx[n0].params.smix).toBe(0);
  await win.locator('[data-stage="smix"]').click();
  await pollEngine(app, s => ins(1)(s).fx[n0].params.smix).toBe(40);

  // play, so the cloud and the strings light up
  // (the window covers the transport)
  await app.locator('.patsong').getByRole('button', { name: 'Song', exact: true }).dispatchEvent('click');
  await app.locator('[data-act="play"]').dispatchEvent('click');
  await pollEngine(app, s => s.transport.playing).toBe(true);
  if (process.env.BLOOM_SHOT) {
    await app.waitForTimeout(1500); // the docs shot wants the bloom fully lit
    await win.screenshot({ path: process.env.BLOOM_SHOT });
  } else {
    // no fixed sleep: playback ran once the position readout left its stopped value (a playback
    // error would surface to the fixture's uncaught-error guard either way)
    const clock = app.locator('.clock[role="button"]');
    const at0 = await clock.textContent();
    await expect.poll(async () => await clock.textContent()).not.toBe(at0);
  }
  await app.locator('[data-act="play"]').click();

  // the next preset replaces the whole set
  await win.locator('.presetbar .arrow').last().click();
  await pollEngine(app, s => ins(1)(s).fx[n0].preset).toBe(1);
  await pollEngine(app, s => ins(1)(s).fx[n0].params.sdamp).toBe(4500);
  if (process.env.BLOOM_SHOT2) await win.screenshot({ path: process.env.BLOOM_SHOT2 });
});

test('in a small window every Bloom control stays reachable', async ({ app }) => {
  await app.setViewportSize({ width: 900, height: 900 });
  await app.locator('.strip[data-ins="1"] .nmrow').click();
  await app.getByText('Add effect', { exact: true }).click();
  const search = app.getByPlaceholder('Search effects, presets and plugins');
  await search.fill('bloom');
  await search.press('Enter');
  const added = ins(1)(await engine(app)).fx.at(-1)!;
  expect(added.type).toBe('bloom'); // exact legacy name must beat another device's alias
  const id = added.id;
  const win = app.locator(`[data-fxwin="${id}"]`);
  await expect(win).toBeVisible();
  // the Pulse on, so the bottom strip is at its widest
  await win.locator('[data-param="lrate"]').click();
  await app.getByText('1/4', { exact: true }).last().click();
  await pollEngine(app, s => ins(1)(s).fx.at(-1)!.params.lrate).toBe(3);
  const wb = (await win.boundingBox())!;
  for (const p of ['route', 'duck', 'highcut', 'ldepth', 'drive', 'sdamp']) {
    const b = (await win.locator(`[data-param="${p}"]`).first().boundingBox())!;
    expect(b.x + b.width, p).toBeLessThanOrEqual(wb.x + wb.width + 0.5);
    expect(b.y + b.height, p).toBeLessThanOrEqual(wb.y + wb.height + 0.5);
  }
  if (process.env.BLOOM_SHOT3) await win.screenshot({ path: process.env.BLOOM_SHOT3 });
});
