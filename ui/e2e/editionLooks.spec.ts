import { expect, test, engine, toolbarSettled } from './fixtures';
import type { Locator } from '@playwright/test';

const palette = ['candy','burnt','press','afterdark'] as const;
const visibleBox = async (el: Locator, width: number, height: number) => {
  await expect(el).toBeVisible();
  const b = (await el.boundingBox())!;
  expect(b.x).toBeGreaterThanOrEqual(0);
  expect(b.y).toBeGreaterThanOrEqual(0);
  expect(b.x+b.width).toBeLessThanOrEqual(width+1);
  expect(b.y+b.height).toBeLessThanOrEqual(height+1);
};

test('all print editions retain real workspaces and search, distinct artwork and lowercase interface', async ({ app }) => {
  await app.setViewportSize({width:1600,height:1000});
  const before = (await engine(app)).project;
  await app.getByRole('button', {name:'Devices',exact:true}).click();
  const variants = [], roleInks = [], monograms = [];
  for (const id of palette) {
    await app.evaluate(async ({ path, id }) => { const m = await import(/* @vite-ignore */ path); m.setTheme(id); }, {path:'/src/ui/theme.ts',id});
    await expect(app.locator('html')).toHaveAttribute('data-cut',id);
    await app.evaluate(() => document.fonts.ready.then(()=>undefined));
    await toolbarSettled(app);
    const imprint = app.locator('[data-edition="'+id+'"]');
    await visibleBox(imprint,1600,1000);
    await expect(imprint.locator('.edition-art')).toBeVisible();
    const logo = (await imprint.locator('.wordmark').boundingBox())!;
    const art = (await imprint.locator('.edition-art').boundingBox())!;
    expect(logo.y+logo.height).toBeLessThanOrEqual(art.y+1);
    await expect(imprint.locator('.stin-logo')).toBeVisible();
    await expect(imprint.locator('.brand-word')).toHaveText('stinstudio');
    const tab = app.locator('.btabs > button').first();
    const box = (await tab.boundingBox())!;
    await tab.hover({position:{x:Math.floor(box.width*.8),y:8}});
    await expect(tab.locator('.nav-mixed')).toHaveCSS('opacity','1');
    await expect.poll(async () => await tab.evaluate(el => el.style.getPropertyValue('--ink-x'))).not.toBe('');
    expect((await tab.boundingBox())!.width).toBe(box.width);
    await expect(tab).toHaveCSS('cursor', /url\(.+(?:data:image\/svg\+xml|stin-cursor\.svg).+\) 3 2, pointer/);
    if (id === 'candy') await app.screenshot({path:'../target/edition-hover-candy.png'});
    await app.mouse.move(400,200);
    await expect.poll(async () => await tab.evaluate(el => el.style.getPropertyValue('--ink-x'))).toBe('');
    await expect(app.locator('.device-title')).toHaveCSS('text-transform','lowercase');
    await expect(app.locator('[data-device-dock]')).toBeVisible();
    await expect(app.locator('[data-docked-channel] .smpwavebox')).toBeVisible();
    variants.push(await imprint.locator('.edition-art').innerHTML());
    monograms.push(await imprint.locator('.mark-ink').innerHTML());
    await app.screenshot({path:'../target/edition-'+id+'.png'});
    await app.locator('[data-sound-search]').click();
    await expect(app.locator('[data-nebula]')).toBeVisible();
    await expect(app.locator('#neb-title')).toHaveCSS('text-transform','lowercase');
    await app.locator('[data-neb-q]').fill('kick');
    await expect(app.locator('[data-neb-row]').first()).toBeVisible();
    roleInks.push(await app.locator('[data-neb-role="drum"] .neb-dot').evaluate(el => getComputedStyle(el).backgroundColor));
    if (id==='candy' || id==='burnt') await app.screenshot({path:'../target/edition-search-'+id+'.png'});
    await app.locator('[data-nebula] .stems-x').click();
    expect((await engine(app)).project).toEqual(before);
  }
  expect(new Set(variants).size).toBe(4);
  expect(new Set(monograms).size).toBe(1);
  expect(new Set(roleInks).size).toBe(4);
  await app.setViewportSize({width:1280,height:800});
  await visibleBox(app.locator('[data-edition="afterdark"]'),1280,800);
  await visibleBox(app.locator('[data-device-dock]'),1280,800);
  await app.emulateMedia({reducedMotion:'reduce'});
  const reducedTab = app.locator('.btabs > button').first();
  await reducedTab.hover();
  expect(await reducedTab.evaluate(el=>el.style.getPropertyValue('--ink-x'))).toBe('');
  await app.mouse.move(400,200);
  // No cutout art or typography leaks into the plain utility theme.
  await app.evaluate(async path => { const m = await import(/* @vite-ignore */ path); m.setTheme('light'); }, '/src/ui/theme.ts');
  await expect(app.locator('[data-edition]')).toHaveCount(0);
  await expect(app.locator('.device-title')).toHaveCSS('text-transform','none');
  expect((await engine(app)).project).toEqual(before);
});
