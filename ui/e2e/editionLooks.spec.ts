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
  const id=await poster.getAttribute('data-backdrop');
  const expected=({dark:'Rubik Dirt',burnt:'Rubik Dirt',afterdark:'Sedgwick Ave Display',lime:'Sedgwick Ave Display',cobalt:'IBM Plex Mono',cherry:'Kavoon',light:'Rubik Dirt',candy:'Kavoon',press:'IM Fell English SC',gold:'Bodoni Moda'} as Record<string,string>)[id!];
  const title=app.locator('.edition-imprint .edition-name');
  const choice=app.getByRole('combobox',{name:'Choose your edition'});
  await expect(poster.locator('.edition-poster-name')).toHaveCount(0);
  await expect(title).toHaveCSS('font-family',new RegExp(expected));
  await expect(app.locator('.device-title')).toHaveCSS('font-family',new RegExp(expected));
  await expect(app.locator('.songName')).toHaveCSS('font-family',/Hanken Grotesk/);
  await expect(choice).toHaveValue(id!);
  await expect(choice.locator('option')).toHaveCount(10);
  await expect(choice).toHaveCSS('cursor',/data:image\/svg/);
  for(const w of [160,220]){
    await app.evaluate(async({path,w})=>{const m=await import(/* @vite-ignore */ path);m.setU('pickW',w);},{path:'/src/state/ui.ts',w});
    await expect.poll(async()=>Math.round((await app.locator('.browser').boundingBox())!.width)).toBe(w);
    await expect(title).toBeVisible();
    const caption=poster.locator('.art-editorial-caption');
    await expect(caption).toBeVisible();
    await expect(caption.locator('text')).toHaveCount(2);
    const bounds=await caption.locator('text').evaluateAll(els=>els.map(el=>{const b=(el as SVGGraphicsElement).getBBox();return {right:b.x+b.width,width:b.width};}));
    expect(bounds.every(b=>b.width>0&&b.right<=170),id ?? 'edition').toBe(true);
    const note=poster.locator('.edition-liner-note');await expect(note).toBeVisible();await expect(note).toHaveAttribute('data-note-source', /.+/);
    await expect(note).toHaveCSS('text-transform','lowercase');
    await expect(note.locator('cite')).toHaveCSS('text-transform','lowercase');
    await expect(app.locator('.edition-quote .quote-reveal')).toHaveCSS('text-transform','lowercase');
    if((await note.getAttribute('data-note-original'))==='true'){
      await expect(note.locator('cite .brand-lockup')).toHaveCount(1);
      await expect(note.locator('cite .brand-lockup .stin-logo')).toBeVisible();
      await expect(note.locator('cite .brand-lockup .brand-word')).toHaveText('stinstudio');
      await expect(note.locator('cite .wordmark')).toHaveCSS('font-size','20px');
      await expect(note.locator('cite')).not.toContainText('— StinStudio');
      const fit=await note.locator('.studio-signature').evaluate(e=>{const a=e.getBoundingClientRect(),b=e.closest('.edition-liner-note')!.getBoundingClientRect();return a.left>=b.left&&a.right<=b.right&&a.top>=b.top&&a.bottom<=b.bottom});
      expect(fit).toBe(true);
    } else await expect(note.locator('cite .studio-signature')).toHaveCount(0);
    const layout=await note.evaluate(el=>{const r=el.getBoundingClientRect(),p=el.closest('.edition-poster')!.getBoundingClientRect(),s=getComputedStyle(el),rgb=(x:string)=>x.match(/[\d.]+/g)!.slice(0,3).map(Number),lum=(x:number[])=>x.map(v=>{v/=255;return v<=.04045?v/12.92:((v+.055)/1.055)**2.4}).reduce((a,v,i)=>a+v*[.2126,.7152,.0722][i],0),bg=lum(rgb(s.backgroundColor)),f=lum(rgb(s.color));return {fits:r.left>=p.left&&r.right<=p.right&&r.top>=p.top&&r.bottom<=p.bottom,contrast:(Math.max(bg,f)+.05)/(Math.min(bg,f)+.05)};});
    expect(layout.fits).toBe(true);expect(layout.contrast).toBeGreaterThanOrEqual(4.5);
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
    await app.getByRole('combobox',{name:'Choose your edition'}).selectOption(id);
    await expect(app.locator('html')).toHaveAttribute('data-cut',id);
    await app.evaluate(() => document.fonts.ready.then(()=>undefined));
    await toolbarSettled(app);
    const imprint = app.locator('[data-edition="'+id+'"]');
    await visibleBox(imprint,1600,1000);
    await expect(imprint.locator('.edition-art')).toBeVisible();
    const loaded=await imprint.locator('.edition-art image').evaluateAll(async els=>Promise.all(els.map(async el=>{const im=new Image();im.src=el.getAttribute('href')!;await im.decode();return im.naturalWidth;})));
    expect(loaded.length).toBeGreaterThan(0);
    expect(loaded.every(w=>w>190)).toBe(true);
    const logo = (await imprint.locator('.edition-brand .wordmark').boundingBox())!;
    const art = (await imprint.locator('.edition-art').boundingBox())!;
    expect(logo.y+logo.height).toBeLessThanOrEqual(art.y+1);
    await expect(imprint.locator('.edition-brand .stin-logo')).toBeVisible();
    await expect(imprint.locator('.edition-brand .brand-word')).toHaveText('stinstudio');
    await expect(imprint.locator('.edition-name')).toHaveText({candy:'Sugar Rush',burnt:'Burnt Sleeve',press:'Press Run',afterdark:'Midnight Session',lime:'Acid Test',cobalt:'Blueprint',cherry:'Cherry 45',gold:'24K'}[id]);
    await expect(imprint.locator('.edition-brand .brand-word .ransom i')).toHaveCount(10);
    const letters = await imprint.locator('.edition-brand .brand-word .ransom i').evaluateAll(els=>els.map(e=>e.className));
    expect(letters).toEqual(Array.from('stinstudio').map((c,i)=>'r'+((i*7+c.charCodeAt(0))%6)));
    const paperStock=await imprint.locator('.edition-brand .ransom :is(.r0,.r5)').evaluateAll(els=>els.map(el=>getComputedStyle(el).backgroundColor));
    expect(new Set(paperStock).size).toBeGreaterThanOrEqual(4);
    expect(paperStock).not.toContain('rgb(255, 255, 255)');
    for(const series of [[3,4,5],[8,9,10]]) {const inks=await imprint.locator('.edition-brand .ransom i').evaluateAll((els,indices)=>indices.map(i=>getComputedStyle(els[i-1]).backgroundColor),series);expect(new Set(inks).size).toBe(3);}
    const newsprint=imprint.locator('.edition-brand .ransom .r5:nth-child(3)');
    await expect(newsprint).toHaveCSS('background-image',/newspaper\.png/);
    await imprint.locator('.edition-brand .wordmark').hover();
    await expect.poll(()=>newsprint.evaluate(el=>getComputedStyle(el).transform)).not.toBe('none');
    const poster = app.locator('[data-backdrop="'+id+'"]');
    await expect(poster).toBeVisible();
    await expect(poster.locator('[data-photo-edition]')).toHaveAttribute('data-photo-edition',id);
    expect(await poster.locator('image').count()).toBeGreaterThan(0);
    await expect(poster.locator('.art-editorial-caption')).toHaveCount(1);
    await expect(poster.locator('.art-editorial-caption text')).toHaveCount(2);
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
    monograms.push(await imprint.locator('.edition-brand .mark-ink').innerHTML());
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
    await app.getByRole('combobox',{name:'Choose your edition'}).selectOption(id);
    await expect(app.locator('html')).not.toHaveAttribute('data-cut',/./);
    const imprint=app.locator('[data-edition="'+id+'"]'),poster=app.locator('[data-backdrop="'+id+'"]');
    await visibleBox(imprint,1600,1000);await expect(poster).toBeVisible();
    await expect(imprint.locator('.edition-name')).toHaveText(id==='dark'?'Black Wax':'White Label');
    const surface=await poster.locator('.edition-poster').evaluate(el=>getComputedStyle(el,'::before').backgroundImage);expect(surface).toContain(id+'.webp');materialSurfaces.add(surface);
    expect(await imprint.locator('.edition-paper').evaluate(el=>getComputedStyle(el,'::before').backgroundImage)).toContain(id+'.webp');
    await expect(poster.locator('image')).toHaveCount(2);
    await expect(poster.locator('.art-editorial-caption')).toHaveCount(1);
    await expect(poster.locator('.art-editorial-caption text')).toHaveCount(2);
    const decoded=await imprint.locator('image').evaluateAll(async els=>Promise.all(els.map(async el=>{const im=new Image();im.src=el.getAttribute('href')!;await im.decode();return im.naturalWidth;})));
    expect(decoded).toHaveLength(2);expect(decoded.every(w=>w>190)).toBe(true);
    await expect(poster.locator('.art-float')).toHaveCSS('animation-play-state','running');
    await posterInk(app,poster);
    await imprint.locator('.edition-quote').focus();await expect(imprint.locator('.quote-reveal')).toHaveCSS('opacity','1');await imprint.locator('.edition-quote').blur();
    await app.mouse.move(400,200);await expect(app.locator('.device-title')).toHaveCSS('text-transform','lowercase');
    await expect(app.locator('.songName')).toHaveCSS('text-transform','lowercase');
    await expect(app.locator('.browser-sound-search')).toHaveCSS('text-transform','lowercase');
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

// Native cursor assets are inspected directly; ordinary Playwright screenshots
// intentionally omit the OS pointer. This sheet shows the exact generated art.
test('the single edition switcher updates real cursor artwork and preserves functional pointer modes', async ({app})=>{
  test.setTimeout(60000);
  await app.setViewportSize({width:1600,height:1000});
  const before=(await engine(app)).project;
  const select=app.getByRole('combobox',{name:'Choose your edition'});
  const samples:{id:string;name:string;url:string;bg:string;fg:string}[]=[];
  for(const id of ['dark','cherry','burnt','afterdark','lime','cobalt','light','candy','press','gold']){
    await select.selectOption(id);
    await expect(app.locator('html')).toHaveAttribute('data-current-edition',id);
    await expect(select).toHaveValue(id);
    const sample=await select.evaluate(el=>{
      const root=getComputedStyle(document.documentElement),cur=getComputedStyle(el).cursor;
      const url=cur.match(/url\("(data:image\/svg\+xml,[^"]+)"\)/)?.[1];
      if(!url)throw Error('Missing actual CSS custom cursor');
      return {id:(el as HTMLSelectElement).value,name:(el as HTMLSelectElement).selectedOptions[0].textContent!,url,bg:root.getPropertyValue('--bg3'),fg:root.getPropertyValue('--fg')};
    });
    expect(decodeURIComponent(sample.url)).toContain('record-groove');
    const normal=await app.locator('.app').evaluate(el=>getComputedStyle(el).cursor);
    expect(decodeURIComponent(normal)).not.toContain('record-groove');
    expect(normal).toContain('default');
    expect(decodeURIComponent(sample.url)).toContain('stroke-width="3.6"');
    samples.push(sample);
    await expect(app.locator('.vsplit')).toHaveCSS('cursor','col-resize');
    expect((await engine(app)).project).toEqual(before);
  }
  expect(new Set(samples.map(s=>s.url)).size).toBe(10);
  const proof=await app.context().newPage();
  await proof.setViewportSize({width:1600,height:680});
  await proof.setContent('<body style="margin:0;background:#151316;color:#fff;font:600 23px system-ui;padding:26px"><h1 style="font-size:30px;margin:0 0 24px">stinstudio / actual edition cursor artwork</h1><div style="display:grid;grid-template-columns:repeat(5,1fr);gap:12px">'+samples.map(s=>'<div style="display:grid;place-items:center;gap:12px;padding:22px;background:'+s.bg+';color:'+s.fg+'"><img style="width:96px;height:96px" src="'+s.url+'"><span>'+s.name+'</span><div style="display:flex;gap:8px"><span style="background:#ffffff;display:grid;place-items:center;width:54px;height:44px"><img style="width:32px;height:32px" src="'+s.url+'"></span><span style="background:#17131b;display:grid;place-items:center;width:54px;height:44px"><img style="width:32px;height:32px" src="'+s.url+'"></span></div><small style="font-size:12px;opacity:.8">32px on white and black</small></div>').join('')+'</div></body>');
  await proof.locator('img').evaluateAll(async els=>Promise.all(els.map(el=>(el as HTMLImageElement).decode())));
  await proof.screenshot({path:'../target/immersive-cursor-proof.png'});
  await proof.close();
});

test('vinyl appears briefly on real library scroll, then restores normal pointer',async({app})=>{
  await app.setViewportSize({width:1280,height:680});
  await app.locator('.btabs > button').nth(2).click();
  const list=app.locator('.browser .scroll').first();
  await expect(list).toBeVisible();
  const canScroll=await list.evaluate(e=>e.scrollHeight>e.clientHeight);
  expect(canScroll).toBe(true);
  // scroll the actual fixture library, no synthetic events
  const wheel=await list.boundingBox();
  await app.mouse.move(wheel!.x+wheel!.width/2,wheel!.y+wheel!.height/2);
  await app.mouse.wheel(0,180);
  await expect.poll(()=>list.evaluate(e=>e.scrollTop)).toBeGreaterThan(0);
  await expect(list).toHaveAttribute('data-scroll-vinyl','true');
  await expect(list).toHaveCSS('cursor',/data:image\/svg/);
  expect(decodeURIComponent(await list.evaluate(e=>getComputedStyle(e).cursor))).toContain('record-groove');
  await expect(list).not.toHaveAttribute('data-scroll-vinyl','true',{timeout:2500});
  await expect(app.locator('.vsplit')).toHaveCSS('cursor','col-resize');
});

test('standalone brand placements use the complete lockup without changing title data',async({app})=>{
  await app.setViewportSize({width:1600,height:1000});
  const before=(await engine(app)).project;
  await app.getByRole('combobox',{name:'Choose your edition'}).selectOption('candy');
  await app.evaluate(async path=>(await import(/* @vite-ignore */ path)).openGuide(),'/src/state/guide.ts');
  const guide=app.locator('.guide .cuthero .brand-lockup');
  await expect(guide.locator('.stin-logo')).toBeVisible();
  await expect(guide.locator('.brand-word')).toHaveText('stinstudio');
  await app.evaluate(async path=>(await import(/* @vite-ignore */ path)).closeGuide(),'/src/state/guide.ts');
  await expect(app.locator('.guide')).toBeHidden();
  await app.evaluate(async path=>(await import(/* @vite-ignore */ path)).openVisuals(),'/src/views/Visuals.tsx');
  const visual=app.locator('.visuals .visname .brand-lockup');
  await expect(visual.locator('.stin-logo')).toBeVisible();
  await expect(visual.locator('.brand-word')).toHaveText('stinstudio');
  await app.keyboard.press('Escape');
  await expect(app.locator('.visuals')).toBeHidden();
  expect((await engine(app)).project).toEqual(before);
});

test('edition liner notes rotate on entry only, preserve project data and retain exact credit',async({app})=>{
  await app.setViewportSize({width:1600,height:1000});
  const before=(await engine(app)).project;
  const choice=app.getByRole('combobox',{name:'Choose your edition'});
  const note=app.locator('.edition-liner-note');
  await choice.selectOption('candy');
  await expect(note).toHaveAttribute('data-note-index','0');
  const firstText=await note.textContent();
  await expect(note).toHaveAttribute('data-note-original','true');
  await choice.selectOption('burnt');
  await choice.selectOption('candy');
  await expect(note).toHaveAttribute('data-note-index','1');
  await expect(note).toHaveAttribute('data-note-original','false');
  await expect(note).toHaveAttribute('data-note-source',/gutenberg/);
  await expect(note.locator('cite')).toHaveText('Zora Neale Hurston');
  const secondText=await note.textContent();expect(secondText).not.toBe(firstText);
  await app.locator('.edition-imprint').hover();
  await expect(note).toHaveAttribute('data-note-index','1');
  await app.evaluate(async path=>(await import(/* @vite-ignore */ path)).setTheme('candy'),'/src/ui/theme.ts');
  await expect(note).toHaveAttribute('data-note-index','1');
  await expect(note).toHaveText(secondText!);
  await choice.selectOption('burnt');await choice.selectOption('candy');
  await expect(note).toHaveAttribute('data-note-index','2');
  await choice.selectOption('burnt');await choice.selectOption('candy');
  await expect(note).toHaveAttribute('data-note-index','0');
  expect((await engine(app)).project).toEqual(before);
});

test('actual cursor artwork follows the hovered edition, decodes completely, and retains native hotspots',async({page})=>{
  await page.setViewportSize({width:1600,height:1000});await page.goto('/');
  const dialog=page.getByRole('dialog',{name:'Choose your edition'});await expect(dialog).toBeVisible();
  const palettes=['Black Wax','Burnt Sleeve','Midnight Session','Acid Test','Blueprint','Cherry 45','White Label','Sugar Rush','Press Run','24K'];
  const urls=new Set<string>();
  // Read the *actual hit-tested* cursor while moving over cards. Never parse a
  // URI at its first closing parenthesis: transforms are part of the SVG.
  const read=async(x:number,y:number)=>page.evaluate(async({x,y})=>{
    const hit=document.elementFromPoint(x,y);if(!hit)throw Error('No pointer target');
    const cursor=getComputedStyle(hit).cursor;
    const m=cursor.match(/^url\("([^"]+)"\)\s+(\d+)\s+(\d+),\s*(pointer|default)$/);
    if(!m)throw Error('Unexpected cursor: '+cursor.slice(-40));
    const [,url,hx,hy,mode]=m;
    if(!url.startsWith('data:image/svg+xml,'))throw Error('Missing local artwork');
    // Native cursor art and recording readers consume the same entire URI.
    const svg=decodeURIComponent(url.slice(url.indexOf(',')+1));
    const doc=new DOMParser().parseFromString(svg,'image/svg+xml');
    if(doc.querySelector('parsererror'))throw Error('Invalid SVG');
    const img=new Image();img.src=url;await img.decode();
    return {url,mode,hx:Number(hx),hy:Number(hy),w:img.naturalWidth,h:img.naturalHeight,record:!!doc.querySelector('.record-groove'),rawParens:/[()]/.test(url)};
  },{x,y});
  for(const name of palettes){
    const card=dialog.getByRole('radio',{name,exact:true});await card.hover();
    const box=(await card.boundingBox())!;const x=box.x+box.width/2,y=box.y+box.height/2;
    await page.mouse.move(x,y,{steps:5});
    const c=await read(x,y);
    expect(c).toMatchObject({mode:'pointer',hx:3,hy:2,w:32,h:32,record:true,rawParens:false});
    urls.add(c.url);
  }
  expect(urls.size).toBe(10);
  await dialog.getByRole('radio',{name:'Sugar Rush',exact:true}).click();
  await page.getByRole('button',{name:'Full studio',exact:true}).first().click();
  const picker=page.getByRole('combobox',{name:'Choose your edition'});await picker.selectOption('gold');
  const pb=(await picker.boundingBox())!;await page.mouse.move(pb.x+pb.width/2,pb.y+pb.height/2,{steps:12});
  const c=await read(pb.x+pb.width/2,pb.y+pb.height/2);expect(c).toMatchObject({mode:'pointer',record:true,w:32,h:32});
  const normal=await page.locator('.app').evaluate(async el=>{const cur=getComputedStyle(el).cursor;const match=cur.match(/^url\("([^"]+)"\) 3 2, default$/);if(!match)throw Error('Invalid arrow');const img=new Image();img.src=match[1];await img.decode();return {w:img.naturalWidth,h:img.naturalHeight,record:decodeURIComponent(match[1]).includes('record-groove')};});
  expect(normal).toEqual({w:32,h:32,record:false});
  const split=page.locator('.vsplit').first();await expect(split).toHaveCSS('cursor','col-resize');
});
