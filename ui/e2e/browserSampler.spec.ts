import { engine, expect, MOD, pollEngine, test } from './fixtures';

// FL: a middle-click on a Browser sample loads it into the open Sampler window (#230), else into the selected sampler channel.
test('middle-clicking Browser samples loads each into the selected or open Sampler, keeping its settings; one Ctrl+Z goes back', async ({ app }, testInfo) => {
  const browser = app.locator('.browser');
  await browser.getByRole('button', { name: 'Library', exact: true }).click();
  const search = browser.getByRole('textbox', { name: 'Search samples' });
  const rows = browser.locator('.fitem');

  const kick0 = (await engine(app)).project.channels!.find(c => c.name === 'Kick')!;
  const kickId = kick0.id;
  const kickOf = async () => (await engine(app)).project.channels!.find(c => c.id === kickId)!;
  const count = (await engine(app)).project.channels!.length;

  // no Sampler window open: the sample goes to the selected channel (the select light), here the Clap
  await app.getByRole('button', { name: 'Channel rack' }).click();
  await app.locator('.rackwin').getByRole('button', { name: 'Select Clap' }).click();
  const clap0 = (await engine(app)).project.channels!.find(c => c.name === 'Clap')!;
  await search.pressSequentially('kick');
  await expect(search).toBeFocused();
  await expect(rows.nth(4)).toBeVisible();
  const firstName = (await rows.nth(0).locator('.nm').textContent())!;
  await rows.nth(0).click({ button: 'middle' });
  await pollEngine(app, s => s.project.channels!.find(c => c.id === clap0.id)!.name).toBe(firstName);
  await app.keyboard.press(`${MOD}+z`);
  await pollEngine(app, s => s.project.channels!.find(c => c.id === clap0.id)).toEqual(clap0);
  await expect(search).toHaveValue('kick');
  await rows.nth(0).click({ button: 'middle' });
  await pollEngine(app, s => s.project.channels!.find(c => c.id === clap0.id)!.name).toBe(firstName);
  const clap1 = (await engine(app)).project.channels!.find(c => c.id === clap0.id)!;
  if (clap1.kind !== 'sample' || clap0.kind !== 'sample') throw new Error('kind');
  expect([clap1.root, clap1.sampler, clap1.vol, clap1.insert]).toEqual([clap0.root, clap0.sampler, clap0.vol, clap0.insert]);
  expect((await engine(app)).project.channels!.length).toBe(count);
  expect(await kickOf()).toEqual(kick0);
  const had = (await engine(app)).project.sources.map(s => s.id);

  // an open Sampler window wins over the selection: open the Kick's Sampler
  await app.locator('.rackwin').getByRole('button', { name: 'Drums Kick' }).click();
  await expect(app.locator('.smpwin')).toBeVisible();

  const sources: number[] = [];
  for (let k = 0; k < 5; k++) {
    const name = (await rows.nth(k).locator('.nm').textContent())!;
    await rows.nth(k).click({ button: 'middle' });
    await pollEngine(app, s => s.project.channels!.find(c => c.id === kickId)!.name).toBe(name);
    const c = await kickOf();
    if (c.kind !== 'sample' || kick0.kind !== 'sample') throw new Error('kind');
    expect(c.root).toBe(kick0.root);
    expect(c.sampler).toEqual(kick0.sampler);
    expect([c.vol, c.pan, c.insert]).toEqual([kick0.vol, kick0.pan, kick0.insert]);
    sources.push(c.source);
    await expect(app.locator('.smpwin .title')).toContainText(name);
  }
  expect(new Set(sources).size).toBe(5);
  // auditioning left no trail: of the kicks it brought in, only the one loaded is still in the project
  const ids = (await engine(app)).project.sources.map(s => s.id);
  expect(sources.filter(id => !had.includes(id) && ids.includes(id))).toEqual([sources[4]]);
  expect(ids.filter(id => !had.includes(id))).toEqual([sources[4]]);
  expect((await engine(app)).project.channels!.length).toBe(count);
  // the middle button scrolled nothing
  expect(await browser.locator('.scroll').evaluate(el => el.scrollTop)).toBe(0);
  await app.screenshot({ path: testInfo.outputPath('middle-click-sampler.png') });

  // one undo step per load
  await app.keyboard.press(`${MOD}+z`);
  await pollEngine(app, s => { const c = s.project.channels!.find(x => x.id === kickId)!; return c.kind === 'sample' && c.source; }).toBe(sources[3]);

  // the Audio tab's project samples load the same way
  await browser.getByRole('button', { name: 'Audio', exact: true }).click();
  const src = browser.locator('.sitem').first();
  const srcName = (await src.locator('.ell').textContent())!;
  await expect(app.locator('.smpwin')).toBeVisible();
  await src.click({ button: 'middle' });
  await pollEngine(app, s => s.project.channels!.find(c => c.id === kickId)!.name).toBe(srcName);
});

// FL's Browser file menu: "Send to selected channel". Disabled, with the reason, when there is no single sampler to send to.
test('right-click a library sample: Send to selected sampler replaces the selected sampler\'s sample; several selected disables it', async ({ app }) => {
  const browser = app.locator('.browser');
  await browser.getByRole('button', { name: 'Library', exact: true }).click();
  await browser.getByRole('textbox', { name: 'Search samples' }).fill('snare');
  const row = browser.locator('.fitem').nth(1);
  await expect(row).toBeVisible();
  const name = (await row.locator('.nm').textContent())!;

  await app.getByRole('button', { name: 'Channel rack' }).click();
  const rack = app.locator('.rackwin');
  await rack.getByRole('button', { name: 'Select Hat' }).click();
  const hat0 = (await engine(app)).project.channels!.find(c => c.name === 'Hat')!;
  const count = (await engine(app)).project.channels!.length;

  await row.click({ button: 'right' });
  const send = app.getByRole('menuitem', { name: /^Send to selected sampler/ });
  await expect(send).toHaveAttribute('aria-disabled', 'false');
  await expect(send).toHaveAttribute('title', /Hat/);
  await send.click();
  await pollEngine(app, s => s.project.channels!.find(c => c.id === hat0.id)!.name).toBe(name);
  const hat1 = (await engine(app)).project.channels!.find(c => c.id === hat0.id)!;
  if (hat1.kind !== 'sample' || hat0.kind !== 'sample') throw new Error('kind');
  expect([hat1.root, hat1.sampler, hat1.insert]).toEqual([hat0.root, hat0.sampler, hat0.insert]);
  expect((await engine(app)).project.channels!.length).toBe(count);

  // Shift+click another name: two channels selected, so no guess which one gets the sample
  await rack.locator('.cname', { hasText: 'Bass' }).click({ modifiers: ['Shift'] });
  await row.click({ button: 'right' });
  await expect(send).toHaveAttribute('aria-disabled', 'true');
  await expect(send).toHaveAttribute('title', /Several channels are selected/);
  await app.keyboard.press('Escape');
  // a middle-click changes nothing either (the status line says why)
  const before = (await engine(app)).project.channels;
  await browser.locator('.fitem').nth(0).click({ button: 'middle' });
  // the click is answered on the status line: wait for that answer, so the nothing-changed
  // comparison only runs once the no-op has actually been handled
  await expect(app.locator('[data-readout]')).toContainText('Several channels are selected');
  expect((await engine(app)).project.channels).toEqual(before);
});
