import { expect, test } from './fixtures';
import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';

// Deterministic source-frame proof of the actual application. Optional retina frame export is
// encoded by macOS AVFoundation at exactly 30 fps, not lossy screen-recording/replayed JPEG.
test('launch motion records the actual opening page', async ({ browser }, info) => {
  test.setTimeout(180000);
  const hq=process.env.STIN_PREVIEW_HQ==='1';
  const context=await browser.newContext({viewport:{width:1280,height:800},deviceScaleFactor:hq?1.5:1,baseURL:info.project.use.baseURL});
  const page=await context.newPage();
  await page.goto('/');
  const chooser=page.getByRole('dialog',{name:'Pick your pressing'});
  await expect(chooser).toBeVisible();
  await page.evaluate(async()=>{await document.fonts.ready;await Promise.all(Array.from(document.images,im=>im.decode().catch(()=>{})));});
  await expect(chooser.locator('.shoot-route')).toHaveCount(7);
  await expect(chooser.locator('.fibre-star')).toHaveCount(208);
  await expect(chooser.locator('.fibre-shoot').first()).toHaveCSS('animation-name','fibre-shoot');
  const routes=await chooser.locator('.shoot-route').evaluateAll(els=>els.map(e=>({...((e as HTMLElement).dataset)})));
  for(const k of ['routeAngle','routeLength','routeCycle','routeTravel']) expect(new Set(routes.map(r=>r[k])).size).toBe(7);
  const focus=async(name:string,id:string)=>{
    await chooser.getByRole('radio',{name,exact:true}).hover();
    await expect(chooser.locator('.first-feature')).toHaveAttribute('data-preview-id',id);
    await page.evaluate(async()=>{await Promise.all(Array.from(document.images,im=>im.decode().catch(()=>{})));});
  };
  await expect(chooser.locator('.first-feature')).toHaveAttribute('data-preview-id','candy');
  await focus('Acid Test','lime');
  await focus('24k Pressing','gold');
  await focus('Sugar Rush','candy');
  await page.mouse.move(20,20);
  await page.waitForTimeout(180);
  await page.evaluate(async()=>{const a=document.querySelector('.opening-starlight')!.getAnimations({subtree:true});for(const x of a)x.pause();await Promise.all(a.map(x=>x.ready));});
  const phase=async(ms:number)=>page.evaluate(t=>{const a=document.querySelector('.opening-starlight')!.getAnimations({subtree:true});for(const x of a)x.currentTime=t;},ms);
  await phase(0);
  const still=await page.screenshot({path:'../target/edition-chooser.png'});
  await phase(3400);
  const second=await page.screenshot();
  expect(still.equals(second)).toBe(false);
  if(hq){
    const dir=resolve('../target/opening-retina-frames');
    mkdirSync(dir,{recursive:true});
    for(let i=0;i<210;i++){
      if(i===75) await focus('Acid Test','lime');
      if(i===145) await focus('24k Pressing','gold');
      await phase(i*1000/30);
      await page.screenshot({path:resolve(dir,String(i).padStart(4,'0')+'.png')});
    }
  }
  await context.close();
});
