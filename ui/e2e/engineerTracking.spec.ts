import { test, expect, engine } from './fixtures';

test('the searchable engineer prepares and records a reviewed role, then typed Stop releases input', async ({app}) => {
  await app.evaluate(async path=>{await (await import(/* @vite-ignore */path)).projectNew();},'/src/state/actions.ts');
  const before=(await engine(app)).project;
  await app.getByRole('button',{name:'Find a command'}).click();
  await app.getByRole('searchbox',{name:'Find a command'}).fill('PTT');
  await app.getByRole('option').filter({hasText:'Push to talk (PTT)'}).click();
  const panel=app.locator('[data-vocal-engineer]');
  const input=panel.locator('[data-vocal-engineer-command]');
  const hold=panel.locator('[data-vocal-engineer-ptt]');
  await expect(hold).toBeEnabled();
  await app.evaluate(()=>{
    const m=(window as any).__waveMock;
    let resolve:((s:string)=>void)|undefined;
    m.speechStatus=async()=>0;
    m.speechBegin=async()=>1;
    m.speechListen=()=>new Promise<string>(r=>resolve=r);
    m.speechEnd=async()=>{resolve?.('Set up lead and ad-libs');};
  });
  await panel.getByRole('button',{name:'Talk',exact:true}).click();
  await expect(panel).toContainText('Listening locally');
  await panel.getByRole('button',{name:'Done speaking',exact:true}).click();
  await expect(input).toHaveValue('Set up lead and ad-libs');
  await expect(panel).toContainText('No microphone, monitoring or recording starts');
  expect((await engine(app)).project).toEqual(before);
  await panel.getByRole('button',{name:'Apply plan',exact:true}).click();
  await expect.poll(async()=> (await engine(app)).project.tracks.filter(t=>/^Vocal (Lead|Ad-lib)$/.test(t.name)).length).toBe(2);
  const plan=async(q:string)=>{
    await input.fill(q);
    await panel.getByRole('button',{name:'Ask / plan',exact:true}).click();
    await panel.getByRole('button',{name:'Apply plan',exact:true}).click();
  };
  await plan('arm ad-libs');
  await expect.poll(async()=> (await engine(app)).project.tracks.filter(t=>t.arm).map(t=>t.name)).toEqual(['Vocal Ad-lib']);
  expect((await engine(app)).transport.rec).toBe(false);
  await plan('start recording');
  await expect.poll(async()=> (await engine(app)).transport.playing).toBe(true);
  expect((await engine(app)).transport.rec).toBe(true);
  await expect(hold).toBeDisabled();
  await expect(panel).toContainText('Recording Vocal Ad-lib');
  await plan('stop recording');
  await expect.poll(async()=> (await engine(app)).transport.playing).toBe(false);
  expect((await engine(app)).transport.rec).toBe(false);
  expect((await engine(app)).transport.monitor).toBe(false);
  await expect(hold).toBeEnabled();
});
