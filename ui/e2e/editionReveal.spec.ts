import { expect,test } from './fixtures';
import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';

const editions=[['Black Wax','dark'],['Burnt Sleeve','burnt'],['Midnight Session','afterdark'],['Acid Test','lime'],['Blueprint','cobalt'],['Cherry 45','cherry'],['White Label','light'],['Sugar Rush','candy'],['Press Run','press'],['24K','gold']] as const;
test('all ten editions have distinct hover reveals without layout displacement or committing a choice', async({page})=>{
  await page.setViewportSize({width:1280,height:800});
  await page.goto('/');
  const dialog=page.getByRole('dialog',{name:'Choose your edition'});
  await expect(dialog).toBeVisible();
  await page.evaluate(()=>document.fonts.ready.then(()=>undefined));
  const first=dialog.locator('.first-feature'),box=await first.boundingBox();
  const art=new Set<string>();
  const materials=new Set<string>();
  for(const [name,id] of editions){
    const card=dialog.getByRole('radio',{name,exact:true});
    await card.hover();
    const reveal=dialog.locator('[data-reveal-edition]');
    await expect(reveal).toHaveAttribute('data-reveal-edition',id);
    await expect(reveal).toHaveAttribute('data-reveal-active','true');
    await expect(first).toHaveAttribute('data-preview-id',id);
    expect(await first.boundingBox()).toEqual(box);
    expect(await first.locator('figcaption b').evaluate(el=>getComputedStyle(el).color)).toBe(await first.locator('.record-cover-title b>span').first().evaluate(el=>getComputedStyle(el).color));
    await expect(first.locator('.record-cover-ink small')).toBeVisible();
    await expect(first.locator('.record-cover-swatches i')).toHaveCount(3);
    if(['gold','afterdark','press'].includes(id))await expect(reveal.locator('svg text')).toHaveCount(0);
    await expect(reveal.locator('.reveal-gold-slip,.reveal-night-ticket,.reveal-print-ticket')).toHaveCount(0);
    await expect(reveal.locator('.reveal-fly-origin,.edition-reveal-line')).toHaveCount(0);
    await expect(card).toHaveAttribute('aria-checked','false');
    expect(await reveal.locator('.edition-reveal-art').innerHTML()).not.toBe('');
    art.add(await reveal.locator('.edition-reveal-art').innerHTML());
    const sprites=await reveal.locator('svg image').evaluateAll(async els=>Promise.all(els.map(async el=>{const href=el.getAttribute('href')!;const im=new Image();im.src=href;await im.decode();return {href,width:im.naturalWidth,height:im.naturalHeight};})));
    expect(sprites.length).toBe(id==='gold'?1:id==='candy'?5:2);
    for(const sprite of sprites){expect(sprite.width).toBeGreaterThan(190);expect(sprite.height).toBeGreaterThan(190);materials.add(sprite.href);}
  }
  expect(art.size).toBe(10);
  expect(materials.size).toBe(20);
  expect(await page.evaluate(()=>localStorage.getItem('wave.theme'))).toBeNull();
  await page.mouse.move(20,20);
  await expect(dialog.locator('[data-reveal-edition]')).toHaveAttribute('data-reveal-active','false');
  await dialog.getByRole('radio',{name:'Sugar Rush',exact:true}).focus();
  await expect(dialog.locator('[data-reveal-edition]')).toHaveAttribute('data-reveal-edition','candy');
  await expect(dialog.locator('[data-reveal-edition]')).toHaveAttribute('data-reveal-active','true');
  await page.emulateMedia({reducedMotion:'reduce'});
  await expect(dialog.locator('.reveal-wrapper-left')).toHaveCSS('animation-name','none');
  await page.keyboard.press('Enter');
  await expect(dialog).toBeHidden();
  expect(await page.evaluate(()=>localStorage.getItem('wave.theme'))).toBe('candy');
});

// Optional deterministic retina capture; normal regression records no video. All source frames
// are actual browser UI renders, with exact CSS animation time and no lossy intermediate JPEGs.
test('hover artwork motion can be captured in actual retina source frames',async({browser},info)=>{
  test.setTimeout(900000);
  const probe=process.env.STIN_FINAL_4K_PROBE==='1';
  const final4K=probe||process.env.STIN_FINAL_4K==='1';
  const fourK=final4K||process.env.STIN_PREVIEW_4K==='1';
  const hq=fourK||process.env.STIN_PREVIEW_HQ==='1';
  let ctx=await browser.newContext({viewport:{width:1280,height:800},deviceScaleFactor:fourK?3:hq?1.5:1,baseURL:info.project.use.baseURL});
  let page=await ctx.newPage();
  await page.addInitScript(()=>localStorage.setItem('wave.mock.noauto','1'));
  await page.goto('/');
  const dialog=page.getByRole('dialog',{name:'Choose your edition'});
  await expect(dialog).toBeVisible();
  await page.evaluate(async()=>{await document.fonts.ready;await Promise.all(Array.from(document.images,im=>im.decode().catch(()=>{})));});
  const hover=async(name:string,id:string)=>{
    await page.mouse.move(20,20);
    await dialog.getByRole('radio',{name,exact:true}).hover();
    await expect(dialog.locator('[data-reveal-edition]')).toHaveAttribute('data-reveal-edition',id);
    await expect(dialog.locator('[data-reveal-edition]')).toHaveAttribute('data-reveal-active','true');
    await page.evaluate(async()=>{await Promise.all(Array.from(document.images,im=>im.decode().catch(()=>{})));await Promise.all(Array.from(document.querySelectorAll('[data-reveal-edition] svg image'),el=>{const im=new Image();im.src=el.getAttribute('href')!;return im.decode();}));const a=document.querySelector('[data-reveal-edition]')!.getAnimations({subtree:true});for(const x of a)x.pause();await Promise.all(a.map(x=>x.ready));for(const x of a)x.currentTime=0;});
  };
  const phase=async(ms:number,sky:number)=>page.evaluate(([t,s])=>{const a=document.querySelector('[data-reveal-edition]')!.getAnimations({subtree:true});for(const x of a)x.currentTime=t;const b=document.querySelector('.opening-starlight')!.getAnimations({subtree:true});for(const x of b)x.currentTime=s;},[ms,sky]);
  await page.evaluate(async()=>{const a=document.querySelector('.opening-starlight')!.getAnimations({subtree:true});for(const x of a)x.pause();await Promise.all(a.map(x=>x.ready));});
  await hover('Sugar Rush','candy');
  await phase(10,1000);const before=await page.screenshot();
  await phase(360,1350);const after=await page.screenshot({path:'../target/record-hover-sugar-rush.png'});
  expect(before.equals(after)).toBe(false);
  await hover('24K','gold');await phase(370,2300);await page.screenshot({path:'../target/record-hover-24k.png'});
  if(hq){
    const dir=resolve(probe?'../target/record-edition-probe-frames':final4K?'../target/record-edition-final-4k-frames':fourK?'../target/record-edition-photo-4k-frames':'../target/record-edition-hover-retina-frames');mkdirSync(dir,{recursive:true});
    if(!probe)for(const [name,id] of editions){
      await hover(name,id);await phase(350,1200);
      await page.screenshot({path:resolve('../target','hover-'+id+(fourK?'-4k.png':'-retina.png'))});
    }
    if(process.env.STIN_PREVIEW_STILLS_ONLY==='1'){await ctx.close();return;}
    // Four-K shows all ten distinct gestures; regular retina shows five.
    const demo=fourK?editions:([['Sugar Rush','candy'],['24K','gold'],['Acid Test','lime'],['Press Run','press'],['Midnight Session','afterdark']] as const);
    const framesPer=probe?0:fourK?36:42;
    for(let ix=0;ix<demo.length;ix++){
      await hover(demo[ix][0],demo[ix][1]);
      for(let j=0;j<framesPer;j++){
        const i=ix*framesPer+j;
        await phase(j*1000/30,i*1000/30);
        await page.screenshot({path:resolve(dir,String(i).padStart(4,'0')+'.png')});
      }
    }
    if(final4K){
      // The second sequence is the actual selected workspace, not a mocked screenshot or
      // composited poster. Click the real edition and first-run action on a blank mock project.
      // The studio's normal 1600x1000 logical view gives its quiet-area poster room;
      // 2.4x device scale is still genuine 3840x2400 source, not an upscale.
      await ctx.close();
      ctx=await browser.newContext({viewport:{width:1600,height:1000},deviceScaleFactor:2.4,baseURL:info.project.use.baseURL});
      page=await ctx.newPage();await page.addInitScript(()=>localStorage.setItem('wave.mock.noauto','1'));await page.goto('/');
      const workspaceDialog=page.getByRole('dialog',{name:'Choose your edition'});
      await workspaceDialog.getByRole('radio',{name:'24K',exact:true}).click();
      await expect(workspaceDialog).toBeHidden();
      const welcome=page.getByRole('dialog',{name:'Make your first beat'});
      await welcome.getByRole('button',{name:'Full studio',exact:true}).first().click();
      await expect(welcome).toBeHidden();
      await page.getByRole('button',{name:'Devices',exact:true}).click();
      await page.evaluate(async(path)=>{const m=await import(/* @vite-ignore */ path);m.setU('pickW',220);m.setU('browserTab','patterns');},'/src/state/ui.ts');
      const workFrames=probe?12:30;
      for(let ix=0;ix<editions.length;ix++){
        const [name,id]=editions[ix];
        await page.evaluate(()=>{for(const a of document.querySelector('.edition-imprint')?.getAnimations({subtree:true})??[]){try{a.finish();}catch{}}});
        await page.mouse.move(400,200);
        await page.evaluate(async({path,id})=>{const m=await import(/* @vite-ignore */ path);m.setTheme(id);},{path:'/src/ui/theme.ts',id});
        const poster=page.locator('[data-backdrop="'+id+'"]'),imprint=page.locator('[data-edition="'+id+'"]');
        await expect(poster.locator('.edition-poster-name')).toHaveText(name);
        await expect(poster).toHaveCSS('opacity','1');
        await expect(imprint.locator('.quote-rest')).toHaveCSS('opacity','1');
        await page.evaluate(async()=>{await document.fonts.ready;await Promise.all(Array.from(document.querySelectorAll('[data-backdrop] svg image,[data-edition] svg image'),el=>{const im=new Image();im.src=el.getAttribute('href')!;return im.decode();}));const a=document.querySelector('[data-backdrop]')!.getAnimations({subtree:true});for(const x of a)x.pause();await Promise.all(a.map(x=>x.ready));for(const x of a)x.currentTime=0;});
        for(let j=0;j<workFrames;j++){
          if(j===10){await imprint.locator('.wordmark').hover();await page.evaluate(async()=>{const a=document.querySelector('.edition-imprint')!.getAnimations({subtree:true});for(const x of a)x.pause();await Promise.all(a.map(x=>x.ready));for(const x of a)x.currentTime=0;});}
          await page.evaluate(([t,h])=>{for(const x of document.querySelector('[data-backdrop]')!.getAnimations({subtree:true}))x.currentTime=t;if(h>=0)for(const x of document.querySelector('.edition-imprint')!.getAnimations({subtree:true}))x.currentTime=h;},[j*1000/30,(j-10)*1000/30]);
          const i=editions.length*framesPer+ix*workFrames+j;
          if(!probe||j===10)await page.screenshot({path:resolve(dir,String(i).padStart(4,'0')+'.png')});
        }
      }
    }
  }
  await ctx.close();
});
