import { expect, MOD, test, engine } from './fixtures';
const panel=(page:import('@playwright/test').Page)=>page.locator('[data-vocal-engineer]');
const input=(page:import('@playwright/test').Page)=>page.locator('[data-vocal-engineer-command]');
test('toolbar, Help and F1 open the built-in engineer without launching another app', async ({app,context})=>{
  const ways=[()=>app.getByRole('button',{name:'Studio engineer',exact:true}).click(),async()=>{await app.getByRole('menuitem',{name:'Help',exact:true}).click();await app.getByRole('menuitem',{name:/^Studio engineer/}).click({timeout:5000});},()=>app.keyboard.press('F1')];
  for(const way of ways){await way();await expect(panel(app)).toBeVisible();await expect(panel(app).getByRole('button',{name:'Hold to talk'})).toBeVisible();await app.evaluate(async path=>(await import(/* @vite-ignore */path)).closeStudioAssistant(),'/src/state/studioAssistant.ts');await expect(panel(app)).toBeHidden();}
  expect(context.pages()).toHaveLength(1);
});
test('command palette passes a question to local engineer without external app',async({app,context})=>{
  const question='How do I route an effect in the mixer?';await app.keyboard.press(`${MOD}+k`);const search=app.getByRole('searchbox',{name:'Find a command'});await search.fill(question);await search.press('Enter');await expect(input(app)).toHaveValue(question);await panel(app).getByRole('button',{name:'Ask / plan'}).click();await expect(panel(app)).toContainText(/routing|effects|mixer/i);expect(context.pages()).toHaveLength(1);
});
test('blank-project engineer creates original melodies and unarmed named preset without recording, reviews real model plans',async({app})=>{
  await app.evaluate(async path=>{await (await import(/* @vite-ignore */path)).projectNew();},'/src/state/actions.ts');
  await app.getByRole('button',{name:'Studio engineer',exact:true}).click();
  const before=(await engine(app)).project;
  await input(app).fill('make an original 4 bar melody in A minor');await panel(app).getByRole('button',{name:'Ask / plan'}).click();await expect(panel(app)).toContainText('4-bar original melody in A natural minor');expect((await engine(app)).project).toEqual(before);await panel(app).getByRole('button',{name:'Apply plan'}).click();await expect.poll(async()=>(await engine(app)).project.patterns.length).toBe(before.patterns.length+1);const melody=(await engine(app)).project.patterns.at(-1)!;expect(melody.notes.length).toBeGreaterThan(10);
  await input(app).fill('make an Autumn-inspired vocal preset');await panel(app).getByRole('button',{name:'Ask / plan'}).click();await expect(panel(app)).toContainText('Silk Drift');await panel(app).getByRole('button',{name:'Apply plan'}).click();await expect.poll(async()=>(await engine(app)).project.tracks.some(t=>t.name.includes('Silk Drift')&&!t.arm)).toBe(true);await expect.poll(async()=>(await engine(app)).transport.rec).toBe(false);
  await input(app).fill('make a Ken Carson inspired vocal preset');await panel(app).getByRole('button',{name:'Ask / plan'}).click();await expect(panel(app)).toContainText('Voltage Lead');await panel(app).getByRole('button',{name:'Apply plan'}).click();await expect.poll(async()=>(await engine(app)).project.tracks.some(t=>t.name.includes('Voltage Lead')&&!t.arm)).toBe(true);
  await app.evaluate(()=>{(window as any).__waveMock.studioReason=async()=>({answer:'Set tempo and add Lens.',actions:['tempo 145','add effect lens to Master']});});
  await input(app).fill('Make it faster and let me inspect the frequencies');await panel(app).getByRole('button',{name:'Ask / plan'}).click();await expect(panel(app)).toContainText('Set tempo and add Lens.');expect((await engine(app)).project.bpm).not.toBe(145);await panel(app).getByRole('button',{name:'Apply plan'}).click();await expect.poll(async()=>(await engine(app)).project.bpm).toBe(145);await expect.poll(async()=>(await engine(app)).project.inserts.find(m=>m.id===0)?.fx.some(f=>f.type==='lens')).toBe(true);
  await app.evaluate(()=>{(window as any).__waveMock.studioReason=async()=>({answer:'Native atomic changes',actions:['ops [{"op":"setBpm","bpm":111},{"op":"setKey","key":2,"scale":7}]']});});
  await input(app).fill('Give the current session a new atmospheric direction');await panel(app).getByRole('button',{name:'Ask / plan'}).click();await expect(panel(app)).toContainText('Native atomic changes');await panel(app).getByRole('button',{name:'Apply plan'}).click();await expect.poll(async()=>(await engine(app)).project.bpm).toBe(111);await expect.poll(async()=>(await engine(app)).project.key).toBe(2);
  await app.evaluate(()=>{(window as any).__waveMock.studioReason=async()=>({answer:'Explanation only',actions:['tempo 90']});});await input(app).fill('What is the meaning of unusual creative terminology?');await panel(app).getByRole('button',{name:'Ask / plan'}).click();await expect(panel(app)).toContainText('Explanation only');await expect(panel(app).getByRole('button',{name:'Apply plan'})).toHaveCount(0);
  await app.evaluate(()=>{(window as any).__waveMock.studioReason=async()=>({answer:'Invalid tool',actions:['not a real action']});});await input(app).fill('Do something with quantum vibes');await panel(app).getByRole('button',{name:'Ask / plan'}).click();await expect(panel(app)).toContainText(/not supported/);await expect(panel(app).getByRole('button',{name:'Apply plan'})).toHaveCount(0);
});

test('a spoken question from a genuinely blank project answers without recording or creating a track',async({app})=>{
  await app.evaluate(async path=>{await (await import(/* @vite-ignore */path)).projectNew();},'/src/state/actions.ts');const before=(await engine(app)).project;
  await app.getByRole('button',{name:'Studio engineer',exact:true}).click();
  await app.evaluate(()=>{const m=(window as any).__waveMock;let end:(q:string)=>void;m.speechStatus=async()=>0;m.speechBegin=async()=>7;m.speechListen=()=>new Promise<string>(r=>end=r);m.speechEnd=async()=>end('What is the current project BPM?');});
  const hold=panel(app).getByRole('button',{name:'Hold to talk'}),box=await hold.boundingBox();if(!box)throw Error('PTT hidden');await app.mouse.move(box.x+box.width/2,box.y+box.height/2);await app.mouse.down();await expect(panel(app)).toContainText('Listening locally');await app.mouse.up();await expect(panel(app)).toContainText('Current project: '+before.bpm+' BPM');expect((await engine(app)).project).toEqual(before);expect((await engine(app)).transport.rec).toBe(false);
});

test('multiple local edits work offline without a reasoning model', async({app})=>{
  await app.evaluate(async path=>{await (await import(/* @vite-ignore */path)).projectNew();},'/src/state/actions.ts');
  await app.getByRole('button',{name:'Studio engineer',exact:true}).click();
  await app.evaluate(()=>{(window as any).__waveMock.studioReason=async()=>{throw Error('no model');};});
  const before=(await engine(app)).project;
  await input(app).fill('set tempo to 142 and make a four bar melody in A minor');
  await panel(app).getByRole('button',{name:'Ask / plan'}).click();
  await expect(panel(app)).toContainText('Review 2 local DAW actions');
  expect((await engine(app)).project).toEqual(before);
  await panel(app).getByRole('button',{name:'Apply plan'}).click();
  await expect.poll(async()=>(await engine(app)).project.bpm).toBe(142);
  await expect.poll(async()=>(await engine(app)).project.patterns.length).toBe(before.patterns.length+1);
});
