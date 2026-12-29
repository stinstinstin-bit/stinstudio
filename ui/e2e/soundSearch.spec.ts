import { expect, test, engine, pollEngine } from './fixtures';
test('unified Sound Search finds, previews and adds individual sounds without touching the song until Add', async ({ app }) => {
  await app.getByRole('menuitem', { name: 'View', exact: true }).click();
  await app.getByRole('menuitem', { name: 'Cratekeeper · Sound Search…', exact: true }).click();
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
  const crate=app.locator('.plrow').filter({hasText:'Cratekeeper'});
  await expect(crate).toBeVisible();
  await expect(crate).toContainText('sound search');
  await crate.click();
  await expect(app.locator('[data-nebula]')).toBeVisible();
  await expect(app.locator('#neb-title')).toHaveText('Cratekeeper · Sound Search');
  expect((await engine(app)).project).toEqual(before);
});
