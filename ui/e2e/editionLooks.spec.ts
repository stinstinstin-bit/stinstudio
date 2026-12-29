import { expect, test, engine, pollEngine, toolbarSettled } from './fixtures';
import type { Locator, Page } from '@playwright/test';

test.use({ deviceScaleFactor: process.env.STIN_WORKSPACE_4K==='1'?2.4:1 });
// Visual-only fixture: the browser mock has a fake updater; do not let an unrelated mock
// update badge contaminate the catalogue's actual workspace previews. No real app settings.
test.beforeEach(async ({page})=>{await page.addInitScript(()=>localStorage.setItem('wave.mock.noauto','1'));});

const palette = ['candy','burnt','press','afterdark','lime','cobalt','cherry','gold'] as const;
const visibleBox = async (el: Locator, width: number, height: number) => {
  await expect(el).toBeVisible();
  const b = (await el.boundingBox())!;
  expect(b.x).toBeGreaterThanOrEqual(0);
  expect(b.y).toBeGreaterThanOrEqual(0);
  expect(b.x+b.width).toBeLessThanOrEqual(width+1);
  expect(b.y+b.height).toBeLessThanOrEqual(height+1);
};

// Actual composited title, not just the nominal palette token. Every edition must fit at
// both the minimum and default sidebar width and retain accessible ink on solid stock.
const posterInk = async (app:Page,poster:Locator) => {
  const title=poster.locator('.edition-poster-name');
  const id=await poster.getAttribute('data-backdrop');
  const expected=({dark:'Rubik Dirt',burnt:'Rubik Dirt',afterdark:'Sedgwick Ave Display',lime:'Sedgwick Ave Display',cobalt:'IBM Plex Mono',cherry:'Kavoon',light:'Rubik Dirt',candy:'Kavoon',press:'IM Fell English SC',gold:'Bodoni Moda'} as Record<string,string>)[id!];
  await expect(title).toHaveCSS("font-family",new RegExp(expected));
  await expect(app.locator(".edition-imprint .edition-name")).toHaveCSS("font-family",new RegExp(expected));
  await expect(app.locator('.device-title')).toHaveCSS("font-family",new RegExp(expected));
  await expect(app.locator('.songName')).toHaveCSS("font-family",/Hanken Grotesk/);
  for(const w of [160,220]){
    await app.evaluate(async({path,w})=>{const m=await import(/* @vite-ignore */ path);m.setU('pickW',w);},{path:'/src/state/ui.ts',w});
    await expect.poll(async()=>Math.round((await app.locator('.browser').boundingBox())!.width)).toBe(w);
    await expect(title).toBeVisible();
    const result=await title.evaluate(el=>{const s=getComputedStyle(el),r=el.getBoundingClientRect(),range=document.createRange();range.selectNodeContents(el);const rgb=(x:string)=>x.match(/[\d.]+/g)!.slice(0,3).map(Number);const lum=(x:number[])=>x.map(v=>{v/=255;return v<=.04045?v/12.92:((v+.055)/1.055)**2.4}).reduce((a,v,i)=>a+v*[.2126,.7152,.0722][i],0);const fg=lum(rgb(s.color)),bg=lum(rgb(s.backgroundColor));let opacity=1;for(let n:Element|null=el;n&&n.className!=='browser';n=n.parentElement){opacity*=Number(getComputedStyle(n).opacity);if(n.classList.contains('browser'))break;}const fits=Array.from(range.getClientRects()).every(t=>t.left>=r.left-1&&t.right<=r.right+1&&t.top>=r.top-1&&t.bottom<=r.bottom+1);return {contrast:(Math.max(fg,bg)+.05)/(Math.min(fg,bg)+.05),opacity,fit:fits&&el.scrollWidth<=el.clientWidth+1&&el.scrollHeight<=el.clientHeight+1,color:s.color,ink:s.getPropertyValue('--poster-title-ink').trim(),paper:s.backgroundColor};});
    expect(result.opacity).toBe(1);expect(result.contrast).toBeGreaterThanOrEqual(4.5);expect(result.fit).toBe(true);
    const hex=result.ink;const rgb='rgb('+[1,3,5].map(i=>parseInt(hex.slice(i,i+2),16)).join(', ')+')';expect(result.color).toBe(rgb);
    const note=poster.locator('.edition-liner-note');await expect(note).toBeVisible();await expect(note).toHaveAttribute('data-note-source', /.+/);
    const layout=await note.evaluate(el=>{const r=el.getBoundingClientRect(),title=el.nextElementSibling!.getBoundingClientRect(),p=el.closest('.edition-poster')!.getBoundingClientRect(),s=getComputedStyle(el),rgb=(x:string)=>x.match(/[\d.]+/g)!.slice(0,3).map(Number),lum=(x:number[])=>x.map(v=>{v/=255;return v<=.04045?v/12.92:((v+.055)/1.055)**2.4}).reduce((a,v,i)=>a+v*[.2126,.7152,.0722][i],0),bg=lum(rgb(s.backgroundColor)),f=lum(rgb(s.color)),c=lum(rgb(getComputedStyle(el.querySelector('cite')!).color));return {fits:r.left>=p.left&&r.right<=p.right&&r.top>=p.top&&r.bottom<=title.top,contrast:(Math.max(bg,f)+.05)/(Math.min(bg,f)+.05),authorContrast:(Math.max(bg,c)+.05)/(Math.min(bg,c)+.05),author:el.querySelector('cite')!.textContent};});
    expect(layout.fits).toBe(true);expect(layout.contrast).toBeGreaterThanOrEqual(4.5);expect(layout.authorContrast).toBeGreaterThanOrEqual(4.5);expect(layout.author).not.toBe('');
    console.log('liner note',id,w,layout.author,layout.contrast.toFixed(2),layout.authorContrast.toFixed(2));
    console.log('poster ink',await title.textContent(),w,result.contrast.toFixed(2),result.color);
  }
};

test('all print editions retain real workspaces and search, distinct artwork and lowercase interface', async ({ app }) => {
  test.setTimeout(90000);
  await app.setViewportSize({width:1600,height:1000});
  const before = (await engine(app)).project;
  await app.getByRole('button', {name:'Devices',exact:true}).click();
  const variants = [], roleInks = [], monograms = [];
  const materialSurfaces=new Set<string>();
  for (const id of palette) {
    await app.evaluate(async ({ path, id }) => { const m = await import(/* @vite-ignore */ path); m.setTheme(id); }, {path:'/src/ui/theme.ts',id});
    await expect(app.locator('html')).toHaveAttribute('data-cut',id);
    await app.evaluate(() => document.fonts.ready.then(()=>undefined));
    await toolbarSettled(app);
    const imprint = app.locator('[data-edition="'+id+'"]');
    await visibleBox(imprint,1600,1000);
    await expect(imprint.locator('.edition-art')).toBeVisible();
    const loaded=await imprint.locator('.edition-art image').evaluateAll(async els=>Promise.all(els.map(async el=>{const im=new Image();im.src=el.getAttribute('href')!;await im.decode();return im.naturalWidth;})));
    expect(loaded.length).toBeGreaterThan(0);
    expect(loaded.every(w=>w>190)).toBe(true);
    const logo = (await imprint.locator('.wordmark').boundingBox())!;
    const art = (await imprint.locator('.edition-art').boundingBox())!;
    expect(logo.y+logo.height).toBeLessThanOrEqual(art.y+1);
    await expect(imprint.locator('.stin-logo')).toBeVisible();
    await expect(imprint.locator('.brand-word')).toHaveText('stinstudio');
    await expect(imprint.locator('.edition-name')).toHaveText({candy:'Sugar Rush',burnt:'Burnt Sleeve',press:'Press Run',afterdark:'Midnight Session',lime:'Acid Test',cobalt:'Blueprint',cherry:'Cherry 45',gold:'24K'}[id]);
    await expect(imprint.locator('.brand-word .ransom i')).toHaveCount(10);
    const letters = await imprint.locator('.brand-word .ransom i').evaluateAll(els=>els.map(e=>e.className));
    expect(letters).toEqual(Array.from('stinstudio').map((c,i)=>'r'+((i*7+c.charCodeAt(0))%6)));
    const paperStock=await imprint.locator('.ransom :is(.r0,.r5)').evaluateAll(els=>els.map(el=>getComputedStyle(el).backgroundColor));
    expect(new Set(paperStock).size).toBeGreaterThanOrEqual(4);
    expect(paperStock).not.toContain('rgb(255, 255, 255)');
    for(const series of [[3,4,5],[8,9,10]]) {const inks=await imprint.locator('.ransom i').evaluateAll((els,indices)=>indices.map(i=>getComputedStyle(els[i-1]).backgroundColor),series);expect(new Set(inks).size).toBe(3);}
    const newsprint=imprint.locator('.ransom .r5:nth-child(3)');
    await expect(newsprint).toHaveCSS('background-image',/newspaper\.png/);
    await imprint.locator('.wordmark').hover();
    await expect.poll(()=>newsprint.evaluate(el=>getComputedStyle(el).transform)).not.toBe('none');
    const poster = app.locator('[data-backdrop="'+id+'"]');
    await expect(poster).toBeVisible();
    await expect(poster.locator('[data-photo-edition]')).toHaveAttribute('data-photo-edition',id);
    expect(await poster.locator('image').count()).toBeGreaterThan(0);
    if(['gold','afterdark','press'].includes(id))await expect(poster.locator('svg text')).toHaveCount(0);
    await expect(poster).toHaveCSS('pointer-events','none');
    const surface=await poster.locator('.edition-poster').evaluate(el=>getComputedStyle(el,'::before').backgroundImage);
    expect(surface).toContain(id+'.webp');materialSurfaces.add(surface);
    expect(await imprint.locator('.edition-paper').evaluate(el=>getComputedStyle(el,'::before').backgroundImage)).toContain(id+'.webp');
    await expect(poster.locator('.art-float')).toHaveCSS('animation-play-state','running');
    await posterInk(app,poster);
    await imprint.hover();
    await expect(imprint.locator('.quote-reveal')).toHaveCSS('opacity','1');
    await imprint.locator('.edition-quote').focus();
    await expect(imprint.locator('.quote-reveal')).toHaveCSS('opacity','1');
    await imprint.locator('.edition-quote').blur();
    if (id === 'cobalt') await app.screenshot({path:'../target/edition-quote-cobalt.png'});
    if(id==='candy') {
      await app.screenshot({path:'../target/edition-quote-candy.png'});
      await app.locator('.patsong').getByRole('button', {name:'Song',exact:true}).click();
      await app.locator('.tband [data-act="play"]').click();
      await pollEngine(app,s=>s.transport.playing).toBe(true);
      await expect(poster.locator('.art-float')).toHaveCSS('animation-play-state','paused');
      await app.locator('.tband [data-act="play"]').click();
      await pollEngine(app,s=>s.transport.playing).toBe(false);
      await expect(poster.locator('.art-float')).toHaveCSS('animation-play-state','running');
    }
    await app.mouse.move(400,200);
    await expect(app.locator('.songName')).toHaveCSS('text-transform','lowercase');
    await expect(app.locator('.device-dock .winhd .title').first()).toHaveCSS('text-transform','lowercase');
    await expect(app.locator('.pvlab').first()).toHaveCSS('text-transform','lowercase');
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
    await expect(tab.locator('.nav-mixed')).toHaveCSS('opacity','0');
    await expect(app.locator('.device-title')).toHaveCSS('text-transform','lowercase');
    await expect(app.locator('[data-device-dock]')).toBeVisible();
    await expect(app.locator('[data-docked-channel] .smpwavebox')).toBeVisible();
    variants.push(await imprint.locator('.edition-art').innerHTML());
    monograms.push(await imprint.locator('.mark-ink').innerHTML());
    await expect(imprint.locator('.quote-rest')).toHaveCSS('opacity','1');await expect(imprint.locator('.quote-reveal')).toHaveCSS('opacity','0');
    await app.screenshot({path:'../target/edition-matched-workspace-'+id+'.png'});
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
  expect(new Set(variants).size).toBe(palette.length);
  expect(new Set(monograms).size).toBe(1);
  expect(new Set(roleInks).size).toBe(palette.length);
  await app.setViewportSize({width:1280,height:800});
  await visibleBox(app.locator('[data-edition="gold"]'),1280,800);
  await visibleBox(app.locator('[data-device-dock]'),1280,800);
  await app.emulateMedia({reducedMotion:'reduce'});
  await expect(app.locator('[data-backdrop] .art-float')).toHaveCSS('animation-name','none');
  const reducedTab = app.locator('.btabs > button').first();
  await reducedTab.hover();
  expect(await reducedTab.evaluate(el=>el.style.getPropertyValue('--ink-x'))).toBe('');
  await app.mouse.move(400,200);
  // The neutral pair now have their own actual artwork and brand. Their controls retain utility typography.
  await app.emulateMedia({reducedMotion:'no-preference'});
  await app.setViewportSize({width:1600,height:1000});
  for(const id of ['dark','light'] as const){
    await app.evaluate(async ({path,id})=>{const m=await import(/* @vite-ignore */ path);m.setTheme(id);},{path:'/src/ui/theme.ts',id});
    await expect(app.locator('html')).not.toHaveAttribute('data-cut',/./);
    const imprint=app.locator('[data-edition="'+id+'"]'),poster=app.locator('[data-backdrop="'+id+'"]');
    await visibleBox(imprint,1600,1000);await expect(poster).toBeVisible();
    await expect(imprint.locator('.edition-name')).toHaveText(id==='dark'?'Black Wax':'White Label');
    const surface=await poster.locator('.edition-poster').evaluate(el=>getComputedStyle(el,'::before').backgroundImage);expect(surface).toContain(id+'.webp');materialSurfaces.add(surface);
    expect(await imprint.locator('.edition-paper').evaluate(el=>getComputedStyle(el,'::before').backgroundImage)).toContain(id+'.webp');
    await expect(poster.locator('image')).toHaveCount(2);
    const decoded=await imprint.locator('image').evaluateAll(async els=>Promise.all(els.map(async el=>{const im=new Image();im.src=el.getAttribute('href')!;await im.decode();return im.naturalWidth;})));
    expect(decoded).toHaveLength(2);expect(decoded.every(w=>w>190)).toBe(true);
    await expect(poster.locator('.art-float')).toHaveCSS('animation-play-state','running');
    await posterInk(app,poster);
    await imprint.locator('.edition-quote').focus();await expect(imprint.locator('.quote-reveal')).toHaveCSS('opacity','1');await imprint.locator('.edition-quote').blur();
    await app.mouse.move(400,200);await expect(app.locator('.device-title')).toHaveCSS('text-transform','none');
    await expect(imprint.locator('.quote-rest')).toHaveCSS('opacity','1');await expect(imprint.locator('.quote-reveal')).toHaveCSS('opacity','0');
    await app.screenshot({path:'../target/edition-matched-workspace-'+id+'.png'});
  }
  expect((await engine(app)).project).toEqual(before);
  expect(materialSurfaces.size).toBe(10);
});

test('all ten looks are discoverable on first start and Gold persists', async ({ page }) => {
  await page.setViewportSize({width:1280,height:800});
  await page.goto('/');
  const dialog = page.getByRole('dialog',{name:'Choose your edition'});
  await expect(dialog.getByRole('radio')).toHaveCount(10);
  await expect(dialog.locator('.first-lockup .ransom i')).toHaveCount(10);
  await expect(dialog.locator('.wordmark-star')).toHaveCount(0);
  await expect(dialog.locator('.fibre-shoot').first()).toHaveCSS('animation-name','fibre-shoot');
  await expect(dialog.getByRole('radio',{name:'24K',exact:true})).toBeVisible();
  await dialog.getByRole('radio',{name:'24K',exact:true}).hover();
  await expect(dialog.locator('.first-feature')).toHaveAttribute('data-preview-id','gold');
  await dialog.getByRole('radio',{name:'Sugar Rush',exact:true}).focus();
  await expect(dialog.locator('.first-feature')).toHaveAttribute('data-preview-id','candy');
  await page.screenshot({path:'../target/edition-chooser.png'});
  await page.emulateMedia({reducedMotion:'reduce'});
  await expect(dialog.locator('.fibre-shoot').first()).toHaveCSS('animation-name','none');
  await page.setViewportSize({width:760,height:570});
  const gold = dialog.getByRole('radio',{name:'24K',exact:true});
  await gold.scrollIntoViewIfNeeded();
  await gold.focus();
  await page.keyboard.press('Enter');
  await expect(dialog).toBeHidden();
  await expect(page.locator('html')).toHaveAttribute('data-cut','gold');
  expect(await page.evaluate(()=>localStorage.getItem('wave.theme'))).toBe('gold');
});
