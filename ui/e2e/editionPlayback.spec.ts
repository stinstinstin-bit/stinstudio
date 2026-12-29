import { expect, test, engine, pollEngine } from './fixtures';

// Browser integration uses the isolated MockBackend demo only. It gates the UI-to-engine
// boundary: no stop, seek, replay, edit, or Web Audio effect on an in-session palette change.
test('all editions switch silently while the song clock advances, with no transport or project changes', async ({app})=>{
  await app.setViewportSize({width:1440,height:900});
  await app.locator('.patsong').getByRole('button',{name:'Song',exact:true}).click();
  const play=app.locator('[data-act="play"]');await play.click();
  await pollEngine(app,s=>s.transport.playing).toBe(true);
  const before=await engine(app);
  const read=()=>app.evaluate(()=>{
    const w=window as any;const m=w.__waveMock;
    return {rawBeat:m.rawBeat(),at:performance.now(),calls:[...w.__editionSwitchCalls],audio:w.__editionAudioContexts};
  });
  await app.evaluate(()=>{
    const w=window as any, m=w.__waveMock;w.__editionSwitchCalls=[];w.__editionAudioContexts=0;
    for(const key of ['transportPlay','transportStop','transportSet','transportSilence','projectNew','projectOpen','applyOps']){
      if(typeof m[key]!=='function')continue;const original=m[key].bind(m);
      m[key]=(...args:unknown[])=>{w.__editionSwitchCalls.push(key);return original(...args);};
    }
    const Native=w.AudioContext;w.AudioContext=class extends Native{constructor(...a:any[]){super(...a);w.__editionAudioContexts++;}};
  });
  const first=await read();let last=first;const change=app.getByRole('combobox',{name:'Choose your edition'});
  for(const id of ['dark','burnt','afterdark','lime','cobalt','cherry','light','candy','press','gold']){
    await change.selectOption(id);await expect(app.locator('html')).toHaveAttribute('data-current-edition',id);
    const state=await engine(app);expect(state.transport.playing,id).toBe(true);expect(state.transport.startBeat,id).toBe(before.transport.startBeat);
    expect(state.project,id).toEqual(before.project);expect(state.revision,id).toBe(before.revision);expect(state.dirty,id).toBe(before.dirty);
    const now=await read();expect(now.rawBeat,id).toBeGreaterThan(last.rawBeat);expect(now.calls,id).toEqual([]);expect(now.audio,id).toBe(0);last=now;
  }
  const expected=(last.at-first.at)/1000*before.project.bpm/60;
  expect(Math.abs(last.rawBeat-first.rawBeat-expected)).toBeLessThan(.05);
  await play.click();await pollEngine(app,s=>s.transport.playing).toBe(false);
});
