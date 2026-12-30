import { test, expect, engine } from './fixtures';
test('search Summrs and choose the editable Cloudglass preset',async({app})=>{
  await app.evaluate(async path=>{(await import(/* @vite-ignore */ path)).openVocal();},'/src/state/vocalChain.ts');
  const search=app.locator('[data-vocal-search]');
  await search.fill('Summrs');
  await expect(app.locator('[data-vocal-preset]')).toHaveCount(1);
  const item=app.locator('[data-vocal-preset="cloudglass"]');
  await expect(item).toContainText('Cloudglass');
  await item.click();
  await expect(item).toHaveAttribute('aria-selected','true');
  const selected=(await engine(app)).project.inserts.find(m=>m.fx.some(f=>f.type==='lyric'&&f.params['tune.amount']===92))!;
  expect(selected.fx.find(f=>f.type==='fet')!.params.mix).toBe(78);
  expect(selected.fx.find(f=>f.type==='sat')!.params.mix).toBe(28);
});
test('Studio Engineer creates Cloudglass in a blank song without recording',async({app})=>{
  await app.evaluate(async path=>{await (await import(/* @vite-ignore */path)).projectNew();},'/src/state/actions.ts');
  const before=(await engine(app)).project;
  await app.evaluate(async path=>{(await import(/* @vite-ignore */path)).openStudioAssistant();},'/src/state/studioAssistant.ts');
  const panel=app.locator('[data-vocal-engineer]'),input=panel.locator('[data-vocal-engineer-command]');
  await input.fill('Make a Summrs-inspired vocal preset');
  await panel.getByRole('button',{name:'Ask / plan',exact:true}).click();
  await expect(panel).toContainText('Create Cloudglass vocal preset');
  expect((await engine(app)).project).toEqual(before);
  await panel.getByRole('button',{name:'Apply plan',exact:true}).click();
  await expect.poll(async()=> (await engine(app)).project.tracks.some(t=>t.name==='Vocals · Cloudglass'&&!t.arm)).toBe(true);
  expect((await engine(app)).transport).toMatchObject({rec:false,monitor:false,playing:false});
});
