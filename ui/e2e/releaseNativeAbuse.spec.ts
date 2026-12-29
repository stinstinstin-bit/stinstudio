import { test, expect } from '@playwright/test';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
test('native Rust engine survives actual new UI and repeated catalogue changes',async({page,context})=>{
 test.skip(process.env.STIN_NATIVE_ABUSE!=='1','Opt-in isolated native server stress gate');
 test.setTimeout(240000);
 const errs:string[]=[],crashes:string[]=[],socketIssues:string[]=[],requests:any[]=[];
 // No analytics or remote access from the isolated test.
 await context.route('**/*',route=>{const u=new URL(route.request().url());return ['127.0.0.1','localhost'].includes(u.hostname)||u.protocol==='data:'||u.protocol==='blob:' ? route.continue():route.abort();});
 await page.addInitScript(()=>{localStorage.setItem('wave.theme','candy');localStorage.setItem('wave.mock.noauto','1');localStorage.setItem('wave.mock.seen','999.0.0');});
 page.on('pageerror',e=>errs.push(String(e)));page.on('crash',()=>crashes.push('page crash'));
 let wsSeen=false,closedUnexpected=false,closing=false;
 page.on('websocket',ws=>{
  if(!ws.url().includes('127.0.0.1:18787'))return;
  wsSeen=true;ws.on('close',()=>{if(!closing)closedUnexpected=true;});
  ws.on('socketerror',s=>socketIssues.push(String(s)));
  ws.on('framesent',f=>{if(typeof f.payload==='string'){try{const j=JSON.parse(f.payload);if(j.cmd)requests.push(j.cmd)}catch{}}});
 });
 await page.setViewportSize({width:1600,height:1000});await page.goto('/?engine=ws://127.0.0.1:18787');
 await expect(page.locator('.app')).toBeVisible({timeout:45000});
 const guide=page.getByRole('dialog',{name:'Make your first beat'});if(await guide.isVisible())await guide.getByRole('button',{name:'Full studio'}).first().click();
 const play=page.locator('[data-act="play"]');
 await page.locator('.patsong').getByRole('button',{name:'Song',exact:true}).click();await play.click();
 await expect(play).toHaveClass(/\bplay\b/);
 await expect.poll(()=>page.evaluate(()=>(window as any).__synkopaWeb?.audioBlocks??0),{timeout:10000}).toBeGreaterThan(30);
 const picker=page.getByRole('combobox',{name:'Choose your edition'}),ids=['dark','cherry','burnt','afterdark','lime','cobalt','light','candy','press','gold'];
 const start=Date.now(),startAudio=await page.evaluate(()=>(window as any).__synkopaWeb.audioBlocks);
 let switches=0,queries=0,previews=0;
 const samples:any[]=[];const cdp=await context.newCDPSession(page);await cdp.send('Performance.enable');
 const cycles=Number(process.env.STIN_NATIVE_CYCLES||10);
 for(let cycle=0;cycle<cycles;cycle++){
  for(const id of ids){await picker.selectOption(id);switches++;}
  await page.locator('[data-sound-search]').click();await page.locator('[data-neb-src]').selectOption('all');
  const q=page.locator('[data-neb-q]');
  for(const word of ['kick','snare','violin','acid','no-such-look-zz','kick']){await q.fill(word);queries++;}
  const sample=page.locator('[data-neb-row^="sample/"]').filter({hasText:/kick/i}).first();await expect(sample).toBeVisible();await sample.click();previews++;
  await expect(page.locator('[data-neb-wave]')).toBeVisible({timeout:15000});
  if(await page.locator('[data-neb-stop]').isEnabled())await page.locator('[data-neb-stop]').click();
  await q.fill('');await page.locator('[data-neb-src]').selectOption('vertex');await page.locator('[data-neb-row^="vertex/"]').first().click();previews++;
  await page.locator('[data-nebula] .stems-x').click();
  await expect(page.locator('.failwin,.faildlg')).toHaveCount(0);
  expect(errs).toEqual([]);expect(crashes).toEqual([]);expect(closedUnexpected).toBe(false);
  if(cycle%3===0||cycle===cycles-1){const performance=await cdp.send('Performance.getMetrics');const heap=performance.metrics.find(x=>x.name==='JSHeapUsedSize')?.value;const audio=await page.evaluate(()=>(window as any).__synkopaWeb);samples.push({cycle,heapMiB:heap?Math.round(heap/1048576*10)/10:null,...audio});}
  console.log('NATIVE_CYCLE',cycle+1,switches,queries,previews);
  if(cycle===4){await page.setViewportSize({width:1280,height:800});await page.setViewportSize({width:1600,height:1000});}
 }
 // Save from the actual Rust engine, download bytes into this isolated test context,
 // then validate it reopens through browser backend. No preexisting project opened.
 await page.getByRole('button',{name:/^Stop \(back to the start marker/}).click();await expect(play).not.toHaveClass(/\bplay\b/);
 const counts=await page.evaluate(()=>({...((window as any).__synkopaWeb)}));
 expect(counts.audioBlocks).toBeGreaterThan(startAudio+150);expect(counts.frames).toBeGreaterThan(20);expect(wsSeen).toBe(true);expect(closedUnexpected).toBe(false);expect(socketIssues).toEqual([]);

 // Test an actual downloadable save using keyboard action or menu.
 const download=page.waitForEvent('download',{timeout:15000});
 await page.keyboard.press(process.platform==='darwin'?'Meta+s':'Control+s');
 const file=await download;expect(await file.failure()).toBeNull();const name=file.suggestedFilename().endsWith('.zip')?'isolated-stress-project.zip':'isolated-stress-project.stinstudio';const saved=resolve('../target/native-abuse',name);await file.saveAs(saved);
 const chooser=page.waitForEvent('filechooser',{timeout:15000});await page.keyboard.press(process.platform==='darwin'?'Meta+o':'Control+o');const f=await chooser;await f.setFiles(saved);await expect.poll(()=>requests.includes('web_project_open')).toBe(true);await page.waitForTimeout(750);await expect(page.locator('.failwin,.faildlg')).toHaveCount(0);expect(closedUnexpected).toBe(false);expect(errs).toEqual([]);
 const summary={switches,queries,previews,seconds:(Date.now()-start)/1000,errs,crashes,socketIssues,closedUnexpected,audioBlocks:counts.audioBlocks,telemetryFrames:counts.frames,engineRequests:requests.length,distinctCommands:[...new Set(requests)],samples,saveDownloaded:true,reopenRequested:true};
 writeFileSync('../target/native-abuse-result.json',JSON.stringify(summary,null,2));console.log('NATIVE_RESULT',JSON.stringify(summary));
 closing=true;
});
