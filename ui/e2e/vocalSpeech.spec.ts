import { test, expect, engine } from './fixtures';
test('local spoken commands are explicit, reviewed, cancellable and never auto-edit a song', async ({ app }) => {
  await app.evaluate(async path => { const v = await import(/* @vite-ignore */ path); v.openVocal(); }, '/src/state/vocalChain.ts');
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
  await expect(panel).toContainText('Review the transcript, then plan.');
  expect((await engine(app)).project).toEqual(before);
  await panel.getByRole('button', {name:'Talk',exact:true}).click();
  await expect(panel).toContainText('Listening locally');
  await panel.getByRole('button', {name:'Cancel',exact:true}).click();
  await expect(panel.getByRole('button',{name:'Talk',exact:true})).toBeVisible();
  await expect(input).toHaveValue('Give me a futuristic electronic vocal');
  expect((await engine(app)).project).toEqual(before);
});
