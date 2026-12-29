import {test,expect} from './fixtures';
const themes=[['Sugar Rush','candy'],['Burnt Sleeve','burnt'],['Black Wax','dark'],['Press Run','press'],['24K','gold'],['Midnight Session','afterdark'],['Acid Test','lime'],['Blueprint','cobalt'],['Cherry 45','cherry'],['White Label','light']] as const;
test('photo-led editorial index: actual art, one actual workspace preview, stable selection',async({browser},info)=>{
 test.setTimeout(120000);
 const ctx=await browser.newContext({viewport:{width:1280,height:800},deviceScaleFactor:process.env.STIN_EDITORIAL_PREVIEW_4K==="1"?3:1,baseURL:info.project.use.baseURL});
 const page=await ctx.newPage();await page.goto('/');
 const dialog=page.getByRole('dialog',{name:'Choose your edition'});await expect(dialog).toBeVisible();
 await page.evaluate(()=>document.fonts.ready);
 await expect(dialog.locator('.edition-rail[data-appearance="dark"] .themecard')).toHaveCount(6);
 await expect(dialog.locator('.edition-rail[data-appearance="light"] .themecard')).toHaveCount(4);
 await expect(dialog.getByRole('radio',{name:'System',exact:true})).toHaveCount(0);
 const dark=await dialog.locator('.edition-rail[data-appearance="dark"]').boundingBox(),light=await dialog.locator('.edition-rail[data-appearance="light"]').boundingBox();
 expect(dark!.x).toBeLessThan(light!.x);
 for(const name of ['Black Wax','Burnt Sleeve','Midnight Session','Acid Test','Blueprint','Cherry 45'])await expect(dialog.locator('.edition-rail[data-appearance="dark"]').getByRole('radio',{name,exact:true})).toBeVisible();
 for(const name of ['White Label','Sugar Rush','Press Run','24K'])await expect(dialog.locator('.edition-rail[data-appearance="light"]').getByRole('radio',{name,exact:true})).toBeVisible();
 await expect(dialog.locator('.record-cover-title .ink-glyph')).not.toHaveCount(0);
 const box=await dialog.locator('.record-cover').boundingBox();
 const selected=new Set();
 for(const [name,id] of themes){
   await dialog.getByRole('radio',{name,exact:true}).hover();
   await expect(dialog.locator('.record-cover')).toHaveAttribute('data-preview-id',id);
   await expect(dialog.locator('.cover-material-layer')).toHaveAttribute('data-material-edition',id);
   await expect(dialog.locator('.record-cover-art svg image')).not.toHaveCount(0);
   await expect(dialog.locator('.record-cover-art .reveal-fly-origin')).toHaveCount(0);
   await expect(dialog.locator('.first-feature-image img')).toHaveCount(1);
   await expect(dialog.locator('.record-catalog .themecard img')).toHaveCount(10);
   expect(await dialog.locator('.record-cover').boundingBox()).toEqual(box);
   const unique=await dialog.locator('.record-cover-art svg image').evaluateAll(async es=>Promise.all(es.map(async e=>{const im=new Image();im.src=e.getAttribute('href')!;await im.decode();return im.naturalWidth;})));
   expect(unique.every((n:number)=>n>190)).toBeTruthy();selected.add(id);
   await page.evaluate(()=>{for(const a of document.querySelector('.record-cover')!.getAnimations({subtree:true})){try{a.finish();}catch{}}});
   if(process.env.STIN_EDITORIAL_PREVIEW_4K==='1'&&['candy','burnt','dark','press','gold'].includes(id))await page.screenshot({path:'../target/editorial-opening-'+id+'-4k.png'});
 }
 expect(selected.size).toBe(10);
 expect(await page.evaluate(()=>localStorage.getItem('wave.theme'))).toBeNull();
 await page.emulateMedia({reducedMotion:'reduce'});await expect(dialog.locator('.cover-detail-a')).toHaveCSS('animation-name','none');await expect(dialog.locator('.record-cover-art .reveal-white-record')).toHaveCSS('animation-name','none');
 await page.getByRole('radio',{name:'Black Wax',exact:true}).click();await expect(dialog).toBeHidden();expect(await page.evaluate(()=>localStorage.getItem('wave.theme'))).toBe('dark');await ctx.close();
});
 test('record-store room plays real local recording and closes before the workbench',async({page})=>{
  await page.addInitScript(()=>{const w=window as any;w.recordStoreContexts=[];w.recordStoreStarts=[];const C=window.AudioContext;w.AudioContext=class extends C{constructor(...args:any[]){super(...args);w.recordStoreContexts.push(this)}};const start=AudioBufferSourceNode.prototype.start;AudioBufferSourceNode.prototype.start=function(...args:any[]){w.recordStoreStarts.push({loop:this.loop,duration:this.buffer?.duration});return start.apply(this,args as any)}});
  await page.goto('/');const dialog=page.getByRole('dialog',{name:'Choose your edition'}),button=dialog.getByRole('button',{name:'Room sound'});
  await expect(button).toHaveAttribute('aria-pressed','false');
  expect(await page.evaluate(()=> (window as any).recordStoreContexts.length)).toBe(0);
  await button.click();await expect(button).toHaveAttribute('aria-pressed','true');
  const loops=await page.evaluate(()=>(window as any).recordStoreStarts.filter((s:any)=>s.loop));expect(loops).toHaveLength(1);expect(loops[0].duration).toBeCloseTo(18.72,2);
  await page.waitForTimeout(350);await dialog.getByRole('radio',{name:'Sugar Rush',exact:true}).hover();
  await expect.poll(()=>page.evaluate(()=> (window as any).recordStoreStarts.filter((s:any)=>!s.loop).length)).toBe(1);
  await dialog.getByRole('radio',{name:'Burnt Sleeve',exact:true}).click();await expect(dialog).toBeHidden();await expect.poll(()=>page.evaluate(()=> (window as any).recordStoreContexts[0].state)).toBe('closed');
 });
