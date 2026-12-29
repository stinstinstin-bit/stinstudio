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
    expect(await first.locator('figcaption b').evaluate(el=>getComputedStyle(el).color)).toBe(await reveal.locator('.edition-reveal-line b').evaluate(el=>getComputedStyle(el).color));
    await expect(reveal.locator('.edition-reveal-line small')).toBeVisible();
    await expect(reveal.locator('.edition-swatches i')).toHaveCount(3);
    if(id==='gold')await expect(reveal.locator('.reveal-gold-disc .art-inscribed-gold')).toHaveText('24k');
    if(id==='afterdark')await expect(reveal.locator('.reveal-night-city .art-inscribed-clock')).toHaveText('2:17 am');
    if(id==='press')await expect(reveal.locator('.reveal-paper-front .art-inscribed-masthead')).toHaveText('vol. 01');
    await expect(reveal.locator('.reveal-gold-slip,.reveal-night-ticket,.reveal-print-ticket')).toHaveCount(0);
    await expect(reveal.locator('.edition-reveal-line')).toHaveCSS('background-color','rgba(0, 0, 0, 0)');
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
  test.setTimeout(480000);
  const fourK=process.env.STIN_PREVIEW_4K==='1';
  const hq=fourK||process.env.STIN_PREVIEW_HQ==='1';
  const ctx=await browser.newContext({viewport:{width:1280,height:800},deviceScaleFactor:fourK?3:hq?1.5:1,baseURL:info.project.use.baseURL});
  const page=await ctx.newPage();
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
  await phase(360,1350);const after=await page.screenshot({path:'../target/hover-sugar-rush.png'});
  expect(before.equals(after)).toBe(false);
  await hover('24K','gold');await phase(370,2300);await page.screenshot({path:'../target/hover-24k.png'});
  if(hq){
    const dir=resolve(fourK?'../target/edition-photo-final-4k-frames':'../target/edition-hover-retina-frames');mkdirSync(dir,{recursive:true});
    for(const [name,id] of editions){
      await hover(name,id);await phase(350,1200);
      await page.screenshot({path:resolve('../target','hover-'+id+(fourK?'-4k.png':'-retina.png'))});
    }
    if(process.env.STIN_PREVIEW_STILLS_ONLY==='1'){await ctx.close();return;}
    // Four-K shows all ten distinct gestures; regular retina shows five.
    const demo=fourK?editions:([['Sugar Rush','candy'],['24K','gold'],['Acid Test','lime'],['Press Run','press'],['Midnight Session','afterdark']] as const);
    const framesPer=fourK?36:42;
    for(let ix=0;ix<demo.length;ix++){
      await hover(demo[ix][0],demo[ix][1]);
      for(let j=0;j<framesPer;j++){
        const i=ix*framesPer+j;
        await phase(j*1000/30,i*1000/30);
        await page.screenshot({path:resolve(dir,String(i).padStart(4,'0')+'.png')});
      }
    }
  }
  await ctx.close();
});
