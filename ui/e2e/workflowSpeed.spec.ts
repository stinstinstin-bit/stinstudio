import { expect, test, engine, pollEngine } from './fixtures';
const metric=(name:string,t:number,actions:number,extra:object={})=>console.log('WORKFLOW '+JSON.stringify({name,elapsedMs:Math.round(performance.now()-t),actions,...extra}));
/** All tests operate the isolated built-in sketch, never a user project.
 * Count actual human-level gestures (a filled query counts as one interaction, not one keystroke).
 * Timing is Chromium/mock round-trip, not human performance or hardware audio latency. */
test('baseline: find and add kick through the mouse path',async({app})=>{
  const before=(await engine(app)).project, started=performance.now();
  await app.locator('[data-sound-search]').click();
  await app.locator('[data-neb-q]').fill('kick');
  const result=app.locator('[data-neb-row^="sample/"]').filter({hasText:/kick/i}).first();
  await result.click();
  await expect(app.locator('[data-neb-status]')).toHaveAttribute('data-neb-status','samplePlaying');
  expect((await engine(app)).project).toEqual(before);
  await app.locator('[data-neb-add]').click();
  await pollEngine(app,s=>s.project.channels?.length).toBe((before.channels?.length??0)+1);
  metric('find-audition-add / mouse',started,4);
});
test('continuity: opening sound finder during playback',async({app})=>{
  const play=app.locator('.patsong').getByRole('button',{name:'Song',exact:true});
  await play.click();
  await app.keyboard.press('Space');
  await pollEngine(app,s=>s.transport.playing).toBe(true);
  const started=performance.now();
  await app.locator('[data-sound-search]').click();
  await expect(app.locator('[data-nebula]')).toBeVisible();
  const playing=(await engine(app)).transport.playing; expect(playing).toBe(true);
  metric('open finder while playing',started,1,{playing});
  await app.locator('[data-nebula] .stems-x').click();
  if(playing) await app.keyboard.press('Space');
});
test('baseline: find and replace a selected sound',async({app})=>{
  await app.evaluate(async path=>{const m=await import(/* @vite-ignore */path);m.selectChannel((await (window as any).__waveMock.getState()).project.channels[0].id)},'/src/state/pattern.ts');
  const before=(await engine(app)).project,c=before.channels![0];
  const started=performance.now();
  await app.locator('[data-sound-search]').click();
  await app.locator('[data-neb-q]').fill('rock kick modern');
  await app.locator('[data-neb-row^="sample/"]').filter({hasText:/rock kick modern/i}).first().click();
  await expect(app.locator('[data-neb-status]')).toHaveAttribute('data-neb-status','samplePlaying');
  await app.locator('[data-neb-replace]').click();
  await pollEngine(app,s=>s.project.channels?.find(x=>x.id===c.id)?.name).toMatch(/rock kick modern/i);
  const after=(await engine(app)).project;
  expect(after.channels!.length).toBe(before.channels!.length);
  expect(after.patterns).toEqual(before.patterns);
  metric('find-audition-replace / mouse',started,4);
});

test('fast path: keyboard search and add first exact sample in three interactions',async({app})=>{
  const before=(await engine(app)).project, started=performance.now();
  await app.keyboard.press('Meta+Shift+f');
  await expect(app.locator('[data-nebula]')).toBeVisible();
  const q=app.locator('[data-neb-q]');
  await q.fill('rock kick modern');
  await expect(app.locator('[data-neb-row^="sample/"]').filter({hasText:/rock kick modern/i}).first()).toBeVisible();
  await q.press('Enter');
  await pollEngine(app,s=>s.project.channels?.length).toBe((before.channels?.length??0)+1);
  expect((await engine(app)).project.channels!.at(-1)?.name).toMatch(/rock kick modern/i);
  metric('find-add / keyboard',started,3);
});
test('fast path: device swap - preserve existing pattern, mix and channel identity',async({app})=>{
  await app.getByRole('button',{name:'Devices',exact:true}).click();
  const before=(await engine(app)).project,c=before.channels![0];
  await app.locator('[data-device-target]').selectOption('c:'+c.id);
  const started=performance.now();
  await app.locator('[data-device-swap]').click();
  const q=app.locator('[data-neb-q]');
  await q.fill('rock kick modern');
  await expect(app.locator('[data-neb-row^="sample/"]').filter({hasText:/rock kick modern/i}).first()).toBeVisible();
  await q.press('Enter');
  await pollEngine(app,s=>s.project.channels!.find(x=>x.id===c.id)?.name).toMatch(/rock kick modern/i);
  const after=(await engine(app)).project;
  expect(after.patterns).toEqual(before.patterns);
  expect(after.channels!.length).toBe(before.channels!.length);
  const next=after.channels!.find(x=>x.id===c.id)!;
  expect([next.vol,next.pan,next.insert]).toEqual([c.vol,c.pan,c.insert]);
  metric('device-swap / keyboard',started,3);
});

test('live sample preview and explicit swap keep playback and pattern intact',async({app})=>{
  await app.evaluate(async path=>{const m=await import(/* @vite-ignore */path);m.selectChannel((await (window as any).__waveMock.getState()).project.channels[0].id)},'/src/state/pattern.ts');
  const before=(await engine(app)).project,c=before.channels![0];
  await app.locator('.patsong').getByRole('button',{name:'Song',exact:true}).click();
  await app.keyboard.press('Space');
  await pollEngine(app,s=>s.transport.playing).toBe(true);
  await app.locator('[data-sound-search]').click();
  await app.locator('[data-neb-q]').fill('rock kick modern');
  await app.locator('[data-neb-row^="sample/"]').filter({hasText:/rock kick modern/i}).first().click();
  await expect(app.locator('[data-neb-status]')).toHaveAttribute('data-neb-status','samplePlaying');
  expect((await engine(app)).transport.playing).toBe(true);
  expect((await engine(app)).project).toEqual(before);
  await app.locator('[data-neb-replace]').click();
  await pollEngine(app,s=>s.project.channels!.find(x=>x.id===c.id)?.name).toMatch(/rock kick modern/i);
  const after=await engine(app);
  expect(after.transport.playing).toBe(true);
  expect(after.project.patterns).toEqual(before.patterns);
});
