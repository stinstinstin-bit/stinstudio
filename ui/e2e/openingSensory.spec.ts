import { test,expect } from './fixtures';
import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
const editions=[['Black Wax','dark'],['Burnt Sleeve','burnt'],['Midnight Session','afterdark'],['Acid Test','lime'],['Blueprint','cobalt'],['Cherry 45','cherry'],['White Label','light'],['Sugar Rush','candy'],['Press Run','press'],['24K','gold']] as const;
test('opening sound defaults on, remembers both choices, and closes before entering studio',async({page})=>{
  await page.addInitScript(()=>{
    const w=window as unknown as {audioProbe:{contexts:AudioContext[],starts:{loop:boolean,length:number}[]},AudioContext:typeof AudioContext};
    w.audioProbe={contexts:[],starts:[]};
    const Native=w.AudioContext;
    w.AudioContext=class extends Native{constructor(...args:ConstructorParameters<typeof AudioContext>){super(...args);w.audioProbe.contexts.push(this);}};
    const nativeStart=AudioBufferSourceNode.prototype.start;
    AudioBufferSourceNode.prototype.start=function(...args:Parameters<typeof nativeStart>){w.audioProbe.starts.push({loop:this.loop,length:this.buffer?.length??0});return nativeStart.apply(this,args);};
  });
  await page.goto('/');
  const dialog=page.getByRole('dialog',{name:'Choose your edition'}),toggle=dialog.getByRole('button',{name:'Room sound'});
  const probe=()=>page.evaluate(()=>{const p=(window as any).audioProbe;return {contexts:p.contexts.map((c:AudioContext)=>c.state),starts:p.starts};});
  const saved=()=>page.evaluate(()=>JSON.parse(localStorage.getItem('wave.prefs')??'{}').roomSound);
  await expect(toggle).toHaveAttribute('aria-pressed','true');
  await expect.poll(async()=>(await probe()).contexts.length).toBeGreaterThan(0);
  // A real non-toggle interaction unlocks autoplay where the browser requires it.
  await dialog.locator('.record-catalog-head').click();
  await expect.poll(async()=>(await probe()).contexts.includes('running')).toBe(true);
  await expect.poll(async()=>(await probe()).starts.length).toBeGreaterThan(0);
  expect((await probe()).starts.filter((x:any)=>x.loop)).toHaveLength(0);
  await page.waitForTimeout(350);
  const beforeHover=(await probe()).starts.length;
  await dialog.getByRole('radio',{name:'24K',exact:true}).hover();
  await expect.poll(async()=>(await probe()).starts.length).toBeGreaterThan(beforeHover);
  // Hidden chooser closes its audio without turning the saved preference off.
  await page.evaluate(()=>{Object.defineProperty(document,'hidden',{configurable:true,value:true});document.dispatchEvent(new Event('visibilitychange'));});
  await expect(toggle).toHaveAttribute('aria-pressed','true');
  await expect.poll(async()=>(await probe()).contexts.every((c:string)=>c==='closed')).toBe(true);
  await page.evaluate(()=>{delete (document as any).hidden;document.dispatchEvent(new Event('visibilitychange'));});
  await toggle.click();await expect(toggle).toHaveAttribute('aria-pressed','false');expect(await saved()).toBe(false);
  await page.reload();await expect(toggle).toHaveAttribute('aria-pressed','false');
  await dialog.locator('.record-catalog-head').click();
  expect(await probe()).toEqual({contexts:[],starts:[]});
  await toggle.click();await expect(toggle).toHaveAttribute('aria-pressed','true');expect(await saved()).toBe(true);
  await expect.poll(async()=>(await probe()).starts.length).toBeGreaterThan(0);
  await dialog.getByRole('radio',{name:'Black Wax',exact:true}).click();await expect(dialog).toBeHidden();
  await expect.poll(async()=>(await probe()).contexts.every((c:string)=>c==='closed')).toBe(true);
  const welcome=page.getByRole('dialog',{name:'Make your first beat'});
  if(await welcome.isVisible())await welcome.getByRole('button',{name:'Full studio'}).first().click();
  await page.getByRole('menuitem',{name:'File',exact:true}).click();
  await page.getByRole('menuitem',{name:'Settings…',exact:true}).click();
  const settings=page.getByRole('dialog',{name:'Settings'});
  await settings.getByRole('tab',{name:'Look'}).click();
  const room=settings.getByRole('switch',{name:'Room sound'});
  await expect(room).toHaveAttribute('aria-checked','true');await room.click();
  await expect(room).toHaveAttribute('aria-checked','false');expect(await saved()).toBe(false);
  // Simulate a fresh chooser in this isolated browser while retaining saved preferences.
  await page.evaluate(()=>localStorage.removeItem('wave.theme'));await page.reload();
  await expect(toggle).toHaveAttribute('aria-pressed','false');await dialog.locator('.record-catalog-head').click();
  expect(await probe()).toEqual({contexts:[],starts:[]});
});
test('actual stock photographs move, native cursor hotspot is local, and typography is loaded',async({page})=>{
  await page.setViewportSize({width:1280,height:800});await page.goto('/');
  const dialog=page.getByRole('dialog',{name:'Choose your edition'}),c=dialog.getByRole('radio',{name:'Press Run',exact:true});
  await c.hover();await expect(dialog.locator('.record-cover')).toHaveAttribute('data-preview-id','press');
  const foil=dialog.locator('.reveal-paper-front');
  await expect(dialog.locator('.first-print-fold,.reveal-fly-origin')).toHaveCount(0);await expect(foil).toHaveCSS('animation-name','rev-news-front');await expect(foil.locator('image')).toHaveCount(1);
  const cursor=await c.evaluate(el=>getComputedStyle(el).cursor);expect(cursor).toMatch(/data:image\/png;base64/);expect(cursor).toContain('4 4, pointer');
  expect(await dialog.locator('.first-feature').evaluate(el=>getComputedStyle(el).cursor)).toMatch(/4 4, default$/);
  await page.evaluate(()=>document.fonts.ready);expect(await dialog.locator('.record-catalog-head h1').evaluate(el=>getComputedStyle(el).fontFamily)).toContain('Averia Serif Libre');
  expect(await page.evaluate(()=>document.fonts.check('700 32px "Averia Serif Libre"'))).toBe(true);
  await page.emulateMedia({reducedMotion:'reduce'});
  await expect(foil).toHaveCSS('animation-name','none');
});
test('capture actual sound-ready start screen at 4k',async({browser},info)=>{
  test.skip(process.env.STIN_SENSORY_4K!=='1','Optional exact-frame quality export');
  test.setTimeout(900000);
  const ctx=await browser.newContext({viewport:{width:1280,height:800},deviceScaleFactor:3,baseURL:info.project.use.baseURL});
  const page=await ctx.newPage();await page.goto('/');
  const dialog=page.getByRole('dialog',{name:'Choose your edition'});await expect(dialog).toBeVisible();
  await page.evaluate(async()=>{await document.fonts.ready;await Promise.all(Array.from(document.images,x=>x.decode().catch(()=>{})));});
  const requested=process.env.STIN_CAPTURE_EDITIONS?.split(',');
  const captureEditions=requested?editions.filter(([,id])=>requested.includes(id)):editions;
  expect(captureEditions.length).toBeGreaterThan(0);
  const dir=resolve(process.env.STIN_CAPTURE_DIR??'../target/record-store-4k-motion-frames');mkdirSync(dir,{recursive:true});
  const settle=async()=>page.evaluate(async()=>{await document.fonts.ready;await Promise.all(Array.from(document.querySelectorAll('.edition-reveal-art image'),el=>{const im=new Image();im.src=el.getAttribute('href')!;return im.decode();}));const all=Array.from(document.querySelectorAll('.opening-starlight,.first-print-change,.edition-reveal,.cover-material-layer')).flatMap(el=>el.getAnimations({subtree:true}));for(const a of all)a.pause();await Promise.all(all.map(a=>a.ready));});
  const frame=async(i:number,phase:number)=>{await page.evaluate(([i,phase])=>{for(const a of document.querySelector('.opening-starlight')!.getAnimations({subtree:true}))a.currentTime=i*1000/30;for(const root of document.querySelectorAll('.first-print-change,.edition-reveal,.cover-material-layer'))for(const a of root.getAnimations({subtree:true}))a.currentTime=phase;},[i,phase]);await page.screenshot({path:resolve(dir,String(i).padStart(4,'0')+'.png')});};
  await expect(dialog.getByRole('button',{name:'Room sound'})).toHaveAttribute('aria-pressed','true');await dialog.locator('.record-catalog-head').click();
  await page.mouse.move(10,10);await settle();
  for(let i=0;i<30;i++)await frame(i,1000);
  // The same real cursor SVG is rendered solely for recording, because browser screenshots exclude OS cursors.
  await page.evaluate(()=>{const marker=document.createElement('img');marker.id='capture-cursor';marker.src='/src/assets/stin-cursor.svg';marker.style.cssText='position:fixed;width:36px;height:36px;z-index:99999;pointer-events:none;display:none';document.body.append(marker);});
  for(let j=0;j<captureEditions.length;j++){
    const [name,id]=captureEditions[j],card=dialog.getByRole('radio',{name,exact:true});
    await card.hover();await expect(dialog.locator('[data-reveal-edition]')).toHaveAttribute('data-reveal-edition',id);
    const b=await card.boundingBox();if(b)await page.evaluate(([x,y])=>{const marker=document.getElementById('capture-cursor')!;Object.assign(marker.style,{display:'block',left:x+'px',top:y+'px'});},[b.x+b.width*.5-3,b.y+b.height*.5-2]);
    await settle();for(let i=0;i<42;i++)await frame(30+j*42+i,i*1000/30);
  }
  await ctx.close();
});
