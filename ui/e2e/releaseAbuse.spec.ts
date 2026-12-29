import { test, expect } from '@playwright/test';
import { generate, describe } from '../perf/gen.mjs';
import { writeFileSync } from 'node:fs';
import { MOD, pollEngine } from './fixtures';

test('large isolated fixture survives concurrent playback, edition and catalogue abuse', async ({page,context}) => {
  test.skip(process.env.STIN_ABUSE!=='1','Opt-in large stress gate');
  test.setTimeout(420000);
  const fixture=generate('large');
  const profile=describe(fixture);
  const errors:string[]=[],crashes:string[]=[],samples:any[]=[];
  page.on('pageerror',e=>errors.push(String(e)));
  page.on('crash',()=>crashes.push('renderer crash'));
  await page.addInitScript((p:any)=>{
    localStorage.setItem('wave.mock.seen','999.0.0');
    localStorage.setItem('wave.mock.noauto','1');
    localStorage.setItem('wave.theme','candy');
    (window as any).__waveFixture=p;
    (window as any).__abuseLongTasks=[];
    try {new PerformanceObserver(list=>{for(const x of list.getEntries())(window as any).__abuseLongTasks.push(x.duration)}).observe({entryTypes:['longtask']});}catch{}
  },fixture);
  await page.setViewportSize({width:1600,height:1000});
  await page.goto('/');
  const guide=page.getByRole('dialog',{name:'Make your first beat'});
  if(await guide.isVisible())await guide.getByRole('button',{name:'Full studio'}).first().click();
  await expect(page.locator('.app')).toBeVisible();
  const cdp=await context.newCDPSession(page);await cdp.send('Performance.enable');
  const measure=async(cycle:number)=>{
    await cdp.send('HeapProfiler.collectGarbage');
    const vals=await cdp.send('Performance.getMetrics');
    const metrics=Object.fromEntries(vals.metrics.map(m=>[m.name,m.value]));
    const dom=await cdp.send('Memory.getDOMCounters');
    const sample={cycle,heapMiB:Math.round(metrics.JSHeapUsedSize/1048576*10)/10,nodes:dom.nodes,listeners:dom.jsEventListeners,documents:dom.documents};
    samples.push(sample);console.log('ABUSE_SAMPLE',JSON.stringify(sample));
  };
  const fingerprint=()=>page.evaluate(async()=>{
    const p=(await (window as any).__waveMock.getState()).project;
    const str=JSON.stringify(p);let h=2166136261;
    for(let i=0;i<str.length;i++)h=Math.imul(h^str.charCodeAt(i),16777619);
    return {hash:h>>>0,bytes:str.length,clips:p.clips.length,tracks:p.tracks.length,channels:p.channels.length};
  });
  const before=await fingerprint();
  expect(before.tracks).toBe(profile.tracks);expect(before.clips).toBe(profile.clips);
  await page.locator('.patsong').getByRole('button',{name:'Song',exact:true}).click();
  await page.locator('[data-act="play"]').click();await pollEngine(page,s=>s.transport.playing).toBe(true);
  const picker=page.getByRole('combobox',{name:'Choose your edition'}),themes=['dark','cherry','burnt','afterdark','lime','cobalt','light','candy','press','gold'];
  // Warm up all expensive paths before collecting baseline and repeat the same paths.
  let switches=0,queries=0,auditions=0,resizeCount=0;
  let started=Date.now();
  const totalCycles=Number(process.env.STIN_ABUSE_CYCLES||18);
  for(let cycle=0;cycle<totalCycles;cycle++){
    for(const id of themes){await picker.selectOption(id);switches++;}
    expect(await page.locator('html').getAttribute('data-current-edition')).toBe('gold');
    await page.locator('[data-sound-search]').click();
    const q=page.locator('[data-neb-q]');await page.locator('[data-neb-src]').selectOption('all');
    for(const word of ['kick','snare','violin','acid','bell','bass','no-such-preset-8a4','kick']){
      await q.fill(word);queries++;
    }
    const row=page.locator('[data-neb-row^="sample/"]').filter({hasText:/kick/i}).first();
    await expect(row).toBeVisible();await row.click();auditions++;
    await expect(page.locator('[data-neb-wave]')).toBeVisible();
    const stop=page.locator('[data-neb-stop]');if(await stop.isEnabled())await stop.click();
    await q.fill('');await page.locator('[data-neb-src]').selectOption('vertex');await page.locator('[data-neb-row^="vertex/"]').first().click();auditions++;
    await page.locator('[data-nebula] .stems-x').click();await expect(page.locator('[data-nebula]')).toBeHidden();
    if(cycle%3===0){await page.setViewportSize({width:1280,height:800});resizeCount++;await page.setViewportSize({width:1600,height:1000});resizeCount++;}
    await expect(page.locator('.failwin,.faildlg')).toHaveCount(0);
    expect(await fingerprint()).toEqual(before);expect(crashes).toEqual([]);expect(errors).toEqual([]);
    if(cycle===2||cycle===5||cycle===11||cycle===totalCycles-1)await measure(cycle);
    console.log('ABUSE_CYCLE',cycle+1,'switches',switches,'queries',queries,'auditions',auditions);
  }
  // Actually change the isolated project, then undo. Theme/search must never change song data accidentally.
  await page.getByRole('button',{name:/^Stop \(back to the start marker/}).click();await pollEngine(page,s=>s.transport.playing).toBe(false);
  await page.locator('[data-sound-search]').click();await page.locator('[data-neb-src]').selectOption('all');await page.locator('[data-neb-q]').fill('kick');
  await page.locator('[data-neb-row^="sample/"]').filter({hasText:/kick/i}).first().click();
  await page.locator('[data-neb-add]').click();await pollEngine(page,s=>s.project.channels?.length).toBe(before.channels+1);
  await page.locator('[data-nebula] .stems-x').click();await page.keyboard.press(`${MOD}+z`);
  await pollEngine(page,s=>s.project.channels?.length).toBe(before.channels);
  // Save/reopen an in-memory template snapshot, no user file or song.
  const projectBeforeTemplate=await fingerprint();
  await page.evaluate(async()=>{const m=(window as any).__waveMock;await m.templateSave('synthetic-release-abuse');await m.templateOpen('synthetic-release-abuse');});
  expect(await fingerprint()).toEqual(projectBeforeTemplate);
  await expect(page.locator('.failwin,.faildlg')).toHaveCount(0);expect(errors).toEqual([]);expect(crashes).toEqual([]);
  const longs=await page.evaluate(()=>((window as any).__abuseLongTasks as number[]).sort((a,b)=>a-b));
  const summary={profile,switches,queries,auditions,resizeCount,seconds:(Date.now()-started)/1000,errors,crashes,projectPreserved:true,undo:true,templateRoundTrip:true,heap:samples,longTasks:{count:longs.length,p95:longs[Math.floor(longs.length*.95)]??0,max:longs.at(-1)??0}};
  writeFileSync('../target/release-abuse-tail-result.json',JSON.stringify(summary,null,2));
  console.log('ABUSE_RESULT',JSON.stringify(summary));
});
