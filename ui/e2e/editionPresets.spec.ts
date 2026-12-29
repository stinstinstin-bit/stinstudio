import {test,expect,engine,pollEngine} from './fixtures';
const themes=['dark','burnt','afterdark','lime','cobalt','cherry','light','candy','press','gold'] as const;
test.use({deviceScaleFactor:process.env.STIN_PRESETS_4K==='1'?2.4:1});
test('native Vertex and effect preset surfaces follow all ten editions without modifying their sound',async({app})=>{
 test.setTimeout(90000);await app.setViewportSize({width:1600,height:1000});
 await app.locator('[data-sound-search]').click();await app.locator('[data-neb-src]').selectOption('vertex');
 const pick=app.locator('[data-neb-row^="vertex/"]').first();await pick.click();await app.locator('[data-neb-add]').click();
 await pollEngine(app,s=>s.project.channels!.some(c=>c.kind==='synth')).toBe(true);await app.locator('[data-nebula] .stems-x').click();
 const initial=(await engine(app)).project,c=initial.channels!.find(c=>c.kind==='synth')!,m=initial.inserts.find(m=>m.fx.length>=2)!;
 await app.getByRole('button',{name:'Devices',exact:true}).click();const target=app.locator('[data-device-target]');
 const signatures=new Set<string>();
 const paint=async(el:any)=>el.evaluate((e:Element)=>{const s=getComputedStyle(e),root=getComputedStyle(document.documentElement);const ctx=document.createElement('canvas').getContext('2d')!;const parse=(x:string)=>{ctx.clearRect(0,0,1,1);ctx.fillStyle=x;ctx.fillRect(0,0,1,1);return Array.from(ctx.getImageData(0,0,1,1).data).slice(0,3)};const lum=(xs:number[])=>xs.map(v=>{v/=255;return v<=.04045?v/12.92:((v+.055)/1.055)**2.4}).reduce((a,v,i)=>a+v*[.2126,.7152,.0722][i],0);const fg=lum(parse(s.color)),bg=lum(parse(s.backgroundColor));return {fg:s.color,bg:s.backgroundColor,edge:s.borderColor,accent:root.getPropertyValue('--accent').trim(),contrast:(Math.max(fg,bg)+.05)/(Math.min(fg,bg)+.05)};});
 for(const id of themes){
  await app.evaluate(async({id,path})=>{const m=await import(/* @vite-ignore */ path);m.setTheme(id);},{id,path:'/src/ui/theme.ts'});await app.evaluate(()=>document.fonts.ready);
  await target.selectOption('c:'+c.id);const v=app.locator('[data-docked-channel] .vertexface');await expect(v.locator('.vd-preset')).toBeVisible();
  const vp=v.locator('.vd-preset'),a=await paint(vp);expect(a.contrast).toBeGreaterThanOrEqual(4.5);signatures.add(a.bg+'|'+a.edge);expect(await vp.locator('option').count()).toBeGreaterThan(1);
  const card=v.locator('.vdeck .syn-card').first();await expect(card).toBeVisible();const panel=await paint(card);expect(panel.contrast).toBeGreaterThanOrEqual(4.5);expect(panel.bg).not.toBe('rgba(0, 0, 0, 0)');
  await app.screenshot({path:'../target/edition-preset-vertex-'+id+'.png'});
  await target.selectOption('m:'+m.id);await app.locator('[data-device-fx="'+m.fx[0].id+'"] .device-select').click();const fx=app.locator('[data-docked-fx="'+m.fx[0].id+'"] .presetbar');await expect(fx).toBeVisible();
  const b=await paint(fx);expect(b.bg).toBe(a.bg);expect(b.edge).toBe(a.edge);expect((await engine(app)).project).toEqual(initial);
  console.log(id,JSON.stringify({vertex:a,fx:b}));
  if(['dark','candy','gold'].includes(id))await app.screenshot({path:'../target/edition-preset-fx-'+id+'.png'});
 }
 expect(signatures.size).toBe(10);
 // Changing a preset still works, and a subsequent theme change does not alter that selected sound.
 await target.selectOption('c:'+c.id);const v=app.locator('[data-docked-channel] .vd-preset'),old=await v.inputValue();const next=await v.locator('option').evaluateAll((es,old)=>es.map(e=>(e as HTMLOptionElement).value).find(s=>s!==old&&+s>=0)!,old);await v.selectOption(next);await expect(v).toHaveValue(next);
 const changed=(await engine(app)).project;expect(changed).not.toEqual(initial);
 await app.evaluate(async path=>{const m=await import(/* @vite-ignore */ path);m.setTheme('burnt');},'/src/ui/theme.ts');await expect(v).toHaveValue(next);expect((await engine(app)).project).toEqual(changed);
});


test('preset catalogue and vocal selections match the edition with accessible text',async({app})=>{
 test.setTimeout(90000);await app.setViewportSize({width:1600,height:1000});
 const contrast=async(el:any,row:any)=>{const fg=await el.evaluate((e:Element)=>getComputedStyle(e).color),bg=await row.evaluate((e:Element)=>getComputedStyle(e).backgroundColor);return app.evaluate(([fg,bg])=>{const c=document.createElement('canvas').getContext('2d')!;const lum=(x:string)=>{c.clearRect(0,0,1,1);c.fillStyle=x;c.fillRect(0,0,1,1);return Array.from(c.getImageData(0,0,1,1).data).slice(0,3).reduce((s,v,i)=>{v/=255;return s+[.2126,.7152,.0722][i]*(v<=.04045?v/12.92:((v+.055)/1.055)**2.4)},0)};const a=lum(fg),b=lum(bg);return(Math.max(a,b)+.05)/(Math.min(a,b)+.05)},[fg,bg]);};
 const set=async(id:string)=>{await app.evaluate(async({id,path})=>{const m=await import(/* @vite-ignore */ path);m.setTheme(id);},{id,path:'/src/ui/theme.ts'});await app.evaluate(()=>document.fonts.ready);};
 await app.locator('[data-sound-search]').click();await app.locator('[data-neb-src]').selectOption('vertex');const row=app.locator('[data-neb-row^="vertex/"]').first();await row.click();await expect(row).toHaveAttribute('aria-selected','true');
 const song=(await engine(app)).project;
 for(const id of themes){await set(id);for(const node of await row.locator('.neb-row-name,.neb-row-category,.neb-src').all())expect(await contrast(node,row)).toBeGreaterThanOrEqual(4.5);expect((await engine(app)).project).toEqual(song);if(['candy','afterdark','gold'].includes(id))await app.screenshot({path:'../target/edition-preset-search-'+id+'.png'});}
 await app.locator('[data-nebula] .stems-x').click();await app.evaluate(async path=>{const v=await import(/* @vite-ignore */ path);v.openVocal();},'/src/state/vocalChain.ts');
 const preset=app.locator('[data-vocal-preset]').first();await expect(preset).toBeVisible();await preset.click();await expect(preset).toHaveAttribute('aria-selected','true');const vocal=(await engine(app)).project;
 for(const id of themes){await set(id);for(const node of await preset.locator('b,small').all())expect(await contrast(node,preset)).toBeGreaterThanOrEqual(4.5);expect((await engine(app)).project).toEqual(vocal);if(['candy','afterdark','gold'].includes(id))await app.screenshot({path:'../target/edition-preset-vocal-'+id+'.png'});}
});

test('classic synth preset browser follows the chosen edition and still loads sounds',async({app})=>{
 test.setTimeout(60000);await app.setViewportSize({width:1600,height:1000});await app.locator('[data-sound-search]').click();await app.locator('[data-neb-src]').selectOption('synth');await app.locator('[data-neb-row^="synth/"]').first().click();await app.locator('[data-neb-add]').click();await pollEngine(app,s=>s.project.channels!.some(c=>c.kind==='synth')).toBe(true);await app.locator('[data-nebula] .stems-x').click();
 const initial=(await engine(app)).project,c=initial.channels!.find(c=>c.kind==='synth')!;await app.getByRole('button',{name:'Devices',exact:true}).click();await app.locator('[data-device-target]').selectOption('c:'+c.id);
 const browser=app.locator('[data-docked-channel] .synb');await app.locator('[data-docked-channel] .syn-preset .name').click();await expect(browser).toBeVisible();await expect(browser.locator('.synb-row.on')).toBeVisible();const signatures=new Set<string>();
 for(const id of themes){await app.evaluate(async({id,path})=>{const m=await import(/* @vite-ignore */ path);m.setTheme(id);},{id,path:'/src/ui/theme.ts'});await app.evaluate(()=>document.fonts.ready);const s=await browser.locator('.synb-row.on').evaluate(el=>{const s=getComputedStyle(el);return [s.backgroundColor,s.color,s.boxShadow].join('|')});signatures.add(s);expect((await engine(app)).project).toEqual(initial);if(id==='candy'||id==='afterdark')await app.screenshot({path:'../target/edition-preset-classic-'+id+'.png'});}
 expect(signatures.size).toBeGreaterThanOrEqual(9);await browser.locator('.synb-row:not(.on)').first().click();await pollEngine(app,s=>{const x=s.project.channels!.find(x=>x.id===c.id);return x?.kind==='synth'?x.synth?.preset:undefined;}).not.toBe(c.synth?.preset);
});
