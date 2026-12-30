import {test,expect} from './fixtures';
test('actual 4K left-cover typography comparison, two cases on identical Burnt artwork plus white Sugar Rush',async({browser},info)=>{
 test.skip(process.env.STIN_CAPS_COMPARISON!=='1','Optional casing comparison; actual title is unified');test.setTimeout(90000);const ctx=await browser.newContext({viewport:{width:1280,height:800},deviceScaleFactor:3,baseURL:info.project.use.baseURL});
 const page=await ctx.newPage();await page.goto('/');
 const dialog=page.getByRole('dialog',{name:'Choose your edition'});await expect(dialog).toBeVisible();await page.evaluate(()=>document.fonts.ready);
 await dialog.getByRole('radio',{name:'Burnt Sleeve',exact:true}).hover();
 const settle=async()=>page.evaluate(()=>{for(const a of document.querySelector('.record-cover')!.getAnimations({subtree:true})){try{a.finish();}catch{}}});
 await settle();
 const caps=await page.addStyleTag({content:'.record-cover-title b .title-first,.record-cover-title b .title-last{text-transform:uppercase!important}.record-cover-title b .title-first{font-size:.76em!important}.record-cover-title b .title-last{font-size:.85em!important}'});
 await page.screenshot({path:'../target/editorial-burnt-allcaps-4k.png'});
 await caps.evaluate(el=>el.parentNode?.removeChild(el));
 const mix=await page.addStyleTag({content:'.record-cover-title b .title-first{text-transform:uppercase!important;font-family:var(--cut-poster)!important;font-size:.62em!important;letter-spacing:.015em!important}.record-cover-title b .title-last{text-transform:lowercase!important;font-size:1.11em!important;letter-spacing:-.065em!important}'});
 await page.screenshot({path:'../target/editorial-burnt-mixed-4k.png'});
 await dialog.getByRole('radio',{name:'Sugar Rush',exact:true}).hover();await settle();
 await page.screenshot({path:'../target/editorial-sugar-white-mixed-4k.png'});
 await mix.evaluate(el=>el.parentNode?.removeChild(el));
 await page.screenshot({path:'../target/editorial-sugar-white-lower-4k.png'});
 await ctx.close();
});
test('startup signature is attempted once on fresh launch, honors disabled preference, and does not defer to later clicks',async({browser},info)=>{
 for(const on of [true,false]){
  const ctx=await browser.newContext({baseURL:info.project.use.baseURL});
  const page=await ctx.newPage();await page.addInitScript((on)=>{
    localStorage.setItem('wave.prefs',JSON.stringify({startupSound:on}));
    const w=window as any;w.startupAttempts=[];const play=HTMLMediaElement.prototype.play;
    HTMLMediaElement.prototype.play=function(){if(this.src.includes('stin-startup'))w.startupAttempts.push(this.src);return play.call(this);};
  },on);
  await page.goto('/',{waitUntil:'domcontentloaded'});await expect(page.getByRole('dialog',{name:'Choose your edition'})).toBeVisible();
  expect(await page.evaluate(()=> (window as any).startupAttempts.length)).toBe(on?1:0);
  await page.getByRole('radio',{name:'Black Wax',exact:true}).click();
  expect(await page.evaluate(()=> (window as any).startupAttempts.length)).toBe(on?1:0);
  await ctx.close();
 }
});
test('all ten cover text colors are readable on their actual palette paper',async({page})=>{
 await page.setViewportSize({width:1280,height:800});await page.goto('/');
 const dialog=page.getByRole('dialog',{name:'Choose your edition'});
 for(const name of ['Black Wax','Burnt Sleeve','Midnight Session','Acid Test','Blueprint','Cherry 45','White Label','Sugar Rush','Press Run','24K']){
   await dialog.getByRole('radio',{name,exact:true}).hover();
   const ratios=await dialog.locator('.record-cover').evaluate(el=>{
    const ctx=document.createElement('canvas').getContext('2d')!;
    function luminance(c:string){ctx.clearRect(0,0,1,1);ctx.fillStyle=c;ctx.fillRect(0,0,1,1);const rgb=ctx.getImageData(0,0,1,1).data;return [.2126,.7152,.0722].reduce((sum,w,i)=>{let s=rgb[i]/255;return sum+w*(s<=.04045?s/12.92:((s+.055)/1.055)**2.4);},0)}
    const bg=luminance(getComputedStyle(el).backgroundColor);
    return Array.from(el.querySelectorAll('.record-cover-title b>span,.record-cover-ink strong,.record-cover-ink small,.record-cover-number')).map(t=>{let fg=luminance(getComputedStyle(t).color);return (Math.max(bg,fg)+.05)/(Math.min(bg,fg)+.05)});
   });
   console.log(name,ratios.map(r=>r.toFixed(2)).join(' '));
   expect(Math.min(...ratios)).toBeGreaterThanOrEqual(4.5);
 }
});
