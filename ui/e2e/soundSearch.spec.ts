import { expect, test, engine, pollEngine } from './fixtures';
test('unified Sound Search finds, previews and adds individual sounds without touching the song until Add', async ({ app }) => {
  await app.getByRole('menuitem', { name: 'View', exact: true }).click();
  await app.getByRole('menuitem', { name: 'The Stash · Sound Search…', exact: true }).click();
  const q = app.locator('[data-neb-q]');
  const before = await engine(app);
  await q.fill('kick');
  const result = app.locator('[data-neb-row^="sample/"]').filter({ hasText: /kick/i }).first();
  await expect(result).toBeVisible();
  await result.click();
  await expect(app.locator('[data-neb-status]')).toHaveAttribute('data-neb-status', 'samplePlaying');
  await expect(app.locator('[data-neb-wave]')).toBeVisible();
  expect((await engine(app)).project).toEqual(before.project);
  await app.screenshot({path: '../target/sound-search-light.png'});
  await app.locator('[data-neb-add]').click();
  await pollEngine(app, s => s.project.channels?.length).toBe((before.project.channels?.length ?? 0) + 1);
  await q.fill('violin');
  await expect(app.locator('[data-neb-row="keys/solo-violin"]')).toBeVisible();
  await app.locator('[data-neb-row="keys/solo-violin"]').click();
  await expect(app.locator('[data-neb-add]')).toBeDisabled();
  await expect(app.locator('[data-neb-download]')).toBeVisible();
  await app.screenshot({path: '../target/sound-search-violin.png'});
});

test('dark compact finder is legible and starts from the sidebar', async ({ app }) => {
  await app.setViewportSize({ width: 1280, height: 800 });
  await app.evaluate(async path => { const m = await import(/* @vite-ignore */ path); m.setTheme('dark'); }, '/src/ui/theme.ts');
  await app.locator('[data-sound-search]').click();
  const search = app.locator('[data-neb-q]');
  await search.fill('kick');
  await app.locator('[data-neb-row^="sample/"]').filter({hasText: /kick/i}).first().click();
  await expect(app.locator('[data-neb-wave]')).toBeVisible();
  for (const selector of ['[data-neb-q]', '[data-neb-list]', '[data-neb-stop]', '[data-neb-add]', '[data-neb-replace]']) {
    const b = await app.locator(selector).boundingBox();
    expect(b).not.toBeNull();
    expect(b!.x).toBeGreaterThanOrEqual(0);
    expect(b!.y).toBeGreaterThanOrEqual(0);
    expect(b!.x + b!.width).toBeLessThanOrEqual(1280);
    expect(b!.y + b!.height).toBeLessThanOrEqual(800);
  }
  await app.screenshot({path:'../target/sound-search-dark.png'});
});

test('the new native names remain easy to find by old name or actual musical purpose', async ({ app }) => {
  const before=(await engine(app)).project;
  await app.locator('.btabs').getByRole('button',{name:'Plugins',exact:true}).click();
  const q=app.getByRole('textbox',{name:'Find an instrument or effect'});
  await q.fill('Vertex');
  const synth=app.locator('.plrow').filter({hasText:'Signalcut'});
  await expect(synth).toBeVisible();
  await expect(synth).toContainText('synth');
  await q.fill('sampler');
  await expect(app.locator('.plrow').filter({hasText:'Cutshop'})).toBeVisible();
  await q.fill('Nebula');
  const crate=app.locator('.plrow').filter({hasText:'The Stash'});
  await expect(crate).toBeVisible();
  await expect(crate).toContainText('sound search');
  await crate.click();
  await expect(app.locator('[data-nebula]')).toBeVisible();
  await expect(app.locator('#neb-title')).toHaveText('The Stash · Sound Search');
  expect((await engine(app)).project).toEqual(before);
});

test('familiar plugin names resolve across the real sidebar and unified sound search', async ({ app }) => {
  await app.locator('.btabs').getByRole('button',{name:'Plugins',exact:true}).click();
  const q=app.getByRole('textbox',{name:'Find an instrument or effect'});
  for(const [name,wanted] of [['Serum 2','Signalcut'],['Serum2','Signalcut'],['Massive X','Signalcut'],['Omnisphere','Collage'],['Granulator III','Aftergroove'],['FPC','Pocket'],['Slicex','Cutshop'],['Pro-Q 4','Trimline'],['Melodyne','Mouthprint'],['GrossBeat','Warp']]){
    await q.fill(name);await expect(app.locator('.plrow').filter({hasText:new RegExp(wanted,'i')}).first()).toBeVisible();
  }
  await app.locator('[data-sound-search]').click();await app.locator('[data-neb-src]').selectOption('all');await app.locator('[data-neb-q]').fill('Serum 2');
  const route=app.locator('[data-native-counterparts] button');await expect(route).toContainText('Signalcut');await route.click();
  await expect(q).toHaveValue('Serum 2');await expect(app.locator('.plrow').filter({hasText:'Signalcut'}).first()).toBeVisible();
});


test('empty favorites recover, reopening shows the full catalog, and Deep Cut preserves the search context', async ({app}) => {
  const before = (await engine(app)).project;
  await app.locator('[data-sound-search]').click();
  const list = app.locator('[data-neb-list]');
  await expect(list.locator('[data-neb-row]').first()).toBeVisible();
  await app.locator('[data-neb-favs]').click();
  await expect(app.locator('[data-neb-reset]')).toBeVisible();
  await expect(list).toContainText('No favorites match');
  await app.locator('[data-neb-reset]').click();
  await expect(list.locator('[data-neb-row]').first()).toBeVisible();
  await app.locator('[data-neb-favs]').click();
  await app.locator('[data-nebula] .stems-x').click();
  await app.locator('[data-sound-search]').click();
  await expect(app.locator('[data-neb-favs]')).toHaveAttribute('aria-pressed','false');
  await expect(list.locator('[data-neb-row]').first()).toBeVisible();
  await app.locator('[data-neb-q]').fill('kick');
  await expect(list.locator('[data-neb-row^="sample/"]').filter({hasText:/kick/i}).first()).toBeVisible();
  await app.locator('[data-neb-fit]').click();
  await expect(app.locator('[data-nebula]')).toBeHidden();
  await expect(app.locator('[data-dig]')).toBeVisible();
  await expect(app.locator('[data-dig-q]')).toHaveValue('kick');
  await expect(app.locator('[data-dig-mode="match"]')).toHaveAttribute('aria-selected','true');
  await app.locator('[data-dig-back-stash]').click();
  await expect(app.locator('[data-dig]')).toBeHidden();
  await expect(app.locator('[data-neb-q]')).toHaveValue('kick');
  await expect(list.locator('[data-neb-row^="sample/"]').filter({hasText:/kick/i}).first()).toBeVisible();
  expect((await engine(app)).project).toEqual(before);
});
