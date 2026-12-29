import {test,expect,engine,MOD,pollEngine} from './fixtures';
test('native menu settings and project actions use live studio dialogs and guards',async({app})=>{
  const emit=async(action:string)=>app.evaluate(a=>(window as any).__waveMock.emit('native-menu-action',a),action);
  const before=(await engine(app)).project;
  await emit('settings');await expect(app.locator('.setdlg')).toBeVisible();
  expect((await engine(app)).project).toEqual(before);
  // A native File command cannot mutate the project underneath a modal.
  await emit('new');await emit('open');await emit('save-as');
  await expect(app.locator('.setdlg')).toBeVisible();
  expect((await engine(app)).project).toEqual(before);
  await app.keyboard.press('Escape');await expect(app.locator('.setdlg')).toBeHidden();
  await app.keyboard.press(`${MOD}+,`);await expect(app.locator('.setdlg')).toBeVisible();
  await app.keyboard.press('Escape');await expect(app.locator('.setdlg')).toBeHidden();
  // Real existing guard handles project commands; mock data only.
  await emit('save-as');await pollEngine(app,s=>s.dirty).toBe(false);
  await emit('new');
  await expect.poll(async()=>(await engine(app)).project.clips.length).toBe(0);
});
