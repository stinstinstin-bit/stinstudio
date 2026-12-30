import { test, expect, engine } from './fixtures';
test('local spoken commands are explicit, reviewed, cancellable and never auto-edit a song', async ({ app }) => {
  await app.evaluate(async path => { const v = await import(/* @vite-ignore */ path); v.openStudioAssistant(); }, '/src/state/studioAssistant.ts');
  const panel = app.locator('[data-vocal-engineer]');
  const input = panel.locator('[data-vocal-engineer-command]');
  await expect(panel).toBeVisible();
  const before = (await engine(app)).project;
  // Browser and non-native backends offer typed fallback rather than a cloud mic.
  await panel.getByRole('button', {name:'Talk',exact:true}).click();
  await expect(panel).toContainText('Offline speech unavailable or permission denied.');
  await app.evaluate(() => {
    const m = (window as unknown as { __waveMock: any }).__waveMock;
    let id = 0; const pending = new Map<number,(s:string)=>void>();
    m.speechStatus = async () => 0;
    m.speechBegin = async () => ++id;
    m.speechListen = (n:number) => new Promise<string>(resolve => pending.set(n,resolve));
    m.speechEnd = async (n:number,cancel:boolean) => {
      const resolve=pending.get(n); pending.delete(n);
      resolve?.(cancel?'stale cancelled command':'Give me a futuristic electronic vocal');
    };
  });
  await panel.getByRole('button', {name:'Talk',exact:true}).click();
  await expect(panel).toContainText('Listening locally');
  await panel.getByRole('button', {name:'Done speaking',exact:true}).click();
  await expect(input).toHaveValue('Give me a futuristic electronic vocal');
  await expect(panel).toContainText('Creates a new unarmed vocal lane');
  expect((await engine(app)).project).toEqual(before);
  await panel.getByRole('button', {name:'Talk',exact:true}).click();
  await expect(panel).toContainText('Listening locally');
  await panel.getByRole('button', {name:'Cancel',exact:true}).click();
  await expect(panel.getByRole('button',{name:'Talk',exact:true})).toBeVisible();
  await expect(input).toHaveValue('Give me a futuristic electronic vocal');
  expect((await engine(app)).project).toEqual(before);
});

test('push-to-talk holds, releases, cancels late starts and supports an app-local key binding', async ({ app }) => {
  await app.evaluate(async path => { const v = await import(/* @vite-ignore */ path); v.openStudioAssistant(); }, '/src/state/studioAssistant.ts');
  const panel = app.locator('[data-vocal-engineer]');
  const hold = panel.locator('[data-vocal-engineer-ptt]');
  const input = panel.locator('[data-vocal-engineer-command]');
  await expect(hold).toBeEnabled();
  const before = (await engine(app)).project;
  await app.evaluate(() => {
    const m = (window as any).__waveMock;
    let id=0; const pending=new Map<number,(s:string)=>void>();
    m.pttLog=[]; m.pttDelay=false;
    m.speechStatus=async()=>0;
    m.speechBegin=async()=>{const n=++id;m.pttLog.push(['begin',n]); if(m.pttDelay) await new Promise<void>(resolve=>{m.pttResolve=resolve;});return n;};
    m.speechListen=(n:number)=>new Promise<string>(resolve=>pending.set(n,resolve));
    m.speechEnd=async(n:number,cancel:boolean)=>{m.pttLog.push(['end',n,cancel]);pending.get(n)?.(cancel?'cancelled':'Make my vocal warmer');pending.delete(n);};
  });
  const log=()=>app.evaluate(()=> (window as any).__waveMock.pttLog);
  const pos=await hold.boundingBox(); if(!pos) throw new Error('Missing hold button');
  await app.mouse.move(pos.x+pos.width/2,pos.y+pos.height/2);
  await app.mouse.down();
  await expect(panel).toContainText('Listening locally');
  await expect(hold).toHaveAttribute('aria-pressed','true');
  await app.mouse.up();
  await expect(input).toHaveValue('Make my vocal warmer');
  await expect.poll(log).toEqual([['begin',1],['end',1,false]]);
  await app.evaluate(()=>{(window as any).__waveMock.pttDelay=true;});
  await app.mouse.down();
  await expect.poll(log).toContainEqual(['begin',2]);
  await app.mouse.up();
  await app.evaluate(()=>{const m=(window as any).__waveMock;m.pttDelay=false;m.pttResolve();});
  await expect.poll(log).toContainEqual(['end',2,true]);
  await expect(input).toHaveValue('Make my vocal warmer');
  const binding=panel.locator('[data-vocal-engineer-bind]');
  await binding.click();
  await app.keyboard.press('Control+Alt+P');
  await expect(binding).toHaveText('Ctrl+Alt+P');
  await app.evaluate(async path=>{(await import(/* @vite-ignore */ path)).closeStudioAssistant();},'/src/state/studioAssistant.ts');
  await expect(panel).toBeHidden();
  await app.keyboard.down('Control'); await app.keyboard.down('Alt'); await app.keyboard.down('p');
  await expect(panel).toBeVisible();
  await expect(panel).toContainText('Listening locally');
  await app.keyboard.up('p'); await app.keyboard.up('Alt'); await app.keyboard.up('Control');
  await expect(input).toHaveValue('Make my vocal warmer');
  await expect.poll(log).toContainEqual(['end',3,false]);
  // A deliberately assigned single key works app-wide but ordinary text entry never captures.
  await binding.click(); await app.keyboard.press('q'); await expect(binding).toHaveText('Q');
  await input.focus(); await app.keyboard.press('q');
  expect(await log()).toEqual([['begin',1],['end',1,false],['begin',2],['end',2,true],['begin',3],['end',3,false]]);
  await binding.click(); await app.keyboard.press('Control+Alt+P'); await expect(binding).toHaveText('Ctrl+Alt+P');
  // No assistant microphone capture while the transport is active.
  await app.evaluate(async path=>{await (await import(/* @vite-ignore */ path )).play();},'/src/state/actions.ts');
  await expect.poll(async()=> (await engine(app)).transport.playing).toBe(true);
  await expect(hold).toBeDisabled();
  await input.blur(); await app.keyboard.press('Control+Alt+P');
  expect(await log()).toHaveLength(6);
  await app.evaluate(async path=>{await (await import(/* @vite-ignore */ path )).stop();},'/src/state/actions.ts');
  await expect(hold).toBeEnabled();
  // Lost application focus cancels rather than submitting any speech.
  await app.keyboard.down('Control'); await app.keyboard.down('Alt'); await app.keyboard.down('p');
  await expect(panel).toContainText('Listening locally');
  await app.evaluate(()=>window.dispatchEvent(new Event('blur')));
  await app.keyboard.up('p'); await app.keyboard.up('Alt'); await app.keyboard.up('Control');
  await expect.poll(log).toContainEqual(['end',4,true]);
  expect((await engine(app)).project).toEqual(before);
});

test('push-to-talk is discoverable through command search in a blank project', async ({ app }) => {
  await app.evaluate(async path => { await (await import(/* @vite-ignore */ path)).projectNew(); }, '/src/state/actions.ts');
  await expect.poll(async () => app.evaluate(async path => !(await import(/* @vite-ignore */ path)).vocalTarget(), '/src/state/vocalRec.ts')).toBe(true);
  const before = (await engine(app)).project;
  for (const term of ['PTT', 'push to talk', 'voice assistant']) {
    await app.getByRole('button', { name: 'Find a command' }).click();
    await app.getByRole('searchbox', { name: 'Find a command' }).fill(term);
    await app.getByRole('option').filter({ hasText: 'Push to talk (PTT)' }).click();
    await expect(app.locator('[data-vocal-engineer-ptt]')).toBeEnabled();
    await expect(app.locator('[data-vocal-engineer-bind]')).toBeVisible();
    await app.evaluate(async path => (await import(/* @vite-ignore */ path)).closeStudioAssistant(), '/src/state/studioAssistant.ts');
  }
  expect((await engine(app)).project).toEqual(before);
});
