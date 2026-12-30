import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';

// "Record vocals": one click gives an armed, tuned, monitored track of its own.
vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));
const noop = () => {};
beforeAll(() => {
  const doc = { addEventListener: noop, removeEventListener: noop };
  vi.stubGlobal('window', { addEventListener: noop, removeEventListener: noop, innerWidth: 1600, innerHeight: 900, setTimeout, document: doc });
  vi.stubGlobal('document', doc);
  vi.stubGlobal('requestAnimationFrame', (cb: () => void) => setTimeout(cb, 0));
});

let mock: MockBackend;
let store: typeof import('./store');
let edit: typeof import('./edit');
let A: typeof import('./actions');
let V: typeof import('./vocalRec');
const sync = () => syncEngine(mock, store, edit);

beforeEach(async () => {
  vi.resetModules();
  vi.stubGlobal('localStorage', { getItem: () => null, setItem: noop, removeItem: noop });
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  edit = await import('./edit');
  store = await import('./store');
  A = await import('./actions');
  V = await import('./vocalRec');
  store.setS('catalog', await mock.fxCatalog());
  await mock.on('state', edit.onStateEvent);
  await mock.projectOpen();
  await sync();
});
afterEach(() => { vi.restoreAllMocks(); mock.dispose(); });

const armed = () => store.S.project.tracks.filter(t => t.arm);
const insertOf = (id: number) => store.S.project.inserts.find(m => m.id === id)!;

/** Disarms every track, so that the set-up has to make one. */
async function disarm() {
  const i = store.S.project.tracks.findIndex(t => t.arm);
  if (i >= 0) A.armTrack(i);
  await sync();
  expect(armed()).toHaveLength(0);
}

describe('Record vocals', () => {
  it("puts the sound in front of the effects of a new song's own armed Vocal track", async () => {
    const vocal = armed()[0], fx = insertOf(vocal.insert).fx.map(f => f.id), tracks = store.S.project.tracks.length;
    expect(fx.length).toBeGreaterThan(0);
    await V.recordVocals('Rage Lead');
    await sync();
    expect(armed().map(t => t.id)).toEqual([vocal.id]);
    expect(store.S.project.tracks).toHaveLength(tracks);
    const now = insertOf(vocal.insert).fx;
    expect(now[0].type).toBe('lyric');
    expect(now.slice(1).map(f => f.id)).toEqual(fx);
  });

  it('arms one new track with live autotune on its own mixer track, Record and monitoring on', async () => {
    await disarm();
    const before = JSON.parse(JSON.stringify(store.S.project));
    await V.recordVocals('Rage Lead');
    await sync();
    expect(armed()).toHaveLength(1);
    const track = armed()[0], ins = insertOf(track.insert);
    expect(ins.id).not.toBe(0);
    expect(store.S.project.tracks.filter(t => t.insert === ins.id)).toHaveLength(1);
    expect((store.S.project.channels ?? []).some(c => c.insert === ins.id)).toBe(false);
    const lyric = ins.fx.find(f => f.type === 'lyric')!;
    expect(lyric.params['tune.detect']).toBe(1); // the detector monitoring lets through
    expect(lyric.params['tune.speed']).toBe(0);
    expect(ins.eq?.hp).toBe(90);
    expect(store.S.transport).toMatchObject({ rec: true, recAudio: true, monitor: true, playing: false });
    // nothing that was in the song is touched, and one undo takes all of it back
    expect(store.S.project.clips).toEqual(before.clips);
    await A.undo();
    await sync();
    expect(store.S.project.tracks).toEqual(before.tracks);
    expect(store.S.project.inserts).toEqual(before.inserts);
  });

  it('an unavailable microphone keeps the prepared track but rolls back recording and monitoring', async () => {
    await disarm();
    const before = await mock.getState();
    const status = await mock.audioGetConfig();
    vi.spyOn(mock, 'audioGetConfig').mockResolvedValueOnce({ ...status, inputChannels: 0, inputError: 'device disappeared' });
    await V.recordVocals('Rage Lead'); await sync();
    expect(armed()).toHaveLength(1);
    expect(insertOf(armed()[0].insert).fx.some(f => f.type === 'lyric')).toBe(true);
    expect(store.S.transport).toMatchObject({ rec: before.transport.rec, monitor: before.transport.monitor, recAudio: before.transport.recAudio, recSource: before.transport.recSource });
    expect((await mock.getState()).transport).toMatchObject({ rec: false, monitor: false });
    const N = await import('./notice');
    expect(N.notice()?.msg).toContain('device disappeared');
    await V.recordVocals('Rage Lead'); await sync();
    expect(store.S.transport).toMatchObject({ rec: true, monitor: true });
    expect(armed()).toHaveLength(1);
    expect(N.notice()?.msg).toContain('is ready');
  });

  it('zero channels without an input error is not treated as ready', async () => {
    const status = await mock.audioGetConfig();
    vi.spyOn(mock, 'audioGetConfig').mockResolvedValueOnce({ ...status, inputChannels: 0, inputError: null });
    await V.recordVocals(null); await sync();
    expect((await mock.getState()).transport).toMatchObject({ rec: false, monitor: false });
    expect((await import('./notice')).notice()?.msg).toContain('Nothing heard');
  });

  it('a refusal to enable monitoring rolls back the partial transport request', async () => {
    const real = mock.transportSet.bind(mock);
    vi.spyOn(mock, 'transportSet').mockImplementationOnce(patch => real({ ...patch, monitor: false }));
    await V.recordVocals(null); await sync();
    expect((await mock.getState()).transport).toMatchObject({ rec: false, monitor: false });
    expect((await import('./notice')).notice()?.msg).toContain('Nothing heard');
  });

  it('a failed transport request that already armed the engine is rolled back to the previous settings', async () => {
    await mock.transportSet({ rec: false, monitor: true, recAudio: false, recNotes: true, recSource: 0 }); await sync();
    const before = (await mock.getState()).transport, real = mock.transportSet.bind(mock);
    vi.spyOn(mock, 'transportSet').mockImplementationOnce(async patch => { await real(patch); throw new Error('input init failed'); });
    await V.recordVocals('Rage Lead'); await sync();
    const after = (await mock.getState()).transport;
    expect(after).toMatchObject({ rec: before.rec, monitor: before.monitor, recAudio: before.recAudio, recSource: before.recSource });
    expect(store.S.transport).toMatchObject({ rec: before.rec, monitor: before.monitor, recAudio: before.recAudio, recSource: before.recSource });
    expect((await import('./notice')).notice()?.msg).toContain('input init failed');
  });

  it('another sound before recording changes that track instead of adding one', async () => {
    await disarm();
    await V.recordVocals('Rage Lead');
    await sync();
    const id = armed()[0].id, tracks = store.S.project.tracks.length;
    await V.recordVocals(null);
    await sync();
    expect(armed().map(t => t.id)).toEqual([id]);
    expect(store.S.project.tracks).toHaveLength(tracks);
    expect(insertOf(armed()[0].insert).fx.map(f => f.type)).toEqual(['fet']);
    await V.recordVocals('Dark Flow');
    await sync();
    expect(insertOf(armed()[0].insert).fx.map(f => f.type)).toEqual(['lyric', 'fet']);
  });

  it('a track with a take keeps its sound: the next one gets its own track', async () => {
    await disarm();
    await V.recordVocals('Rage Lead');
    await sync();
    const first = armed()[0], at = store.S.project.tracks.findIndex(t => t.id === first.id);
    const clip = { ...JSON.parse(JSON.stringify(store.S.project.clips[0])), id: store.allocId(), track: at };
    await edit.commit([{ op: 'putClips', clips: [clip] }], 'take');
    await sync();
    await V.recordVocals('Rage Ad-lib');
    await sync();
    expect(armed()).toHaveLength(1);
    expect(armed()[0].id).not.toBe(first.id);
    expect(armed()[0].insert).not.toBe(first.insert);
    expect(armed()[0].name).not.toBe(first.name);
    expect(insertOf(first.insert).fx.some(f => f.type === 'lyric')).toBe(true);
  });

  it('stops a playing song first, so Record does not punch in', async () => {
    await A.play(0);
    await V.recordVocals('Dark Flow');
    await sync();
    expect(store.S.transport.playing).toBe(false);
  });

  it('pick a sound, press Record: the take starts; pressed again it punches out', async () => {
    await disarm();
    await V.recordVocals('Rage Lead');
    await sync();
    A.switchMode(true); // back in PAT meanwhile: a vocal still records in the song
    const play = vi.spyOn(mock, 'transportPlay');
    await A.toggleRec();
    expect(play).toHaveBeenCalledTimes(1);
    expect(store.S.transport).toMatchObject({ rec: true, playing: true });
    await A.toggleRec();
    expect(store.S.transport.rec).toBe(false);
    expect(play).toHaveBeenCalledTimes(1);
  });

  it('Record keeps its usual meaning after that take, and without a picked sound', async () => {
    const play = vi.spyOn(mock, 'transportPlay');
    await A.toggleRec();
    expect(store.S.transport.rec).toBe(true);
    await A.toggleRec();
    expect(store.S.transport.rec).toBe(false);
    expect(play).not.toHaveBeenCalled();
    await V.recordVocals('Rage Lead');
    await A.play();
    await A.stop();
    await A.toggleRec();
    expect(store.S.transport.rec).toBe(false);
    expect(play).toHaveBeenCalledTimes(1);
  });

  it('Bluetooth headphones: says to use wired ones with the set-up, and once per device before a take', async () => {
    const watch = await import('./audioWatch'), N = await import('./notice');
    await mock.audioSetConfig({ ...(await mock.audioGetConfig()), output: "Sam's AirPods Pro" });
    await watch.refreshAudioStatus();
    await A.toggleRec();
    expect(N.notice()?.msg).toContain('AirPods Pro');
    expect(N.notice()?.msg).toContain('wired');
    await A.toggleRec();
    N.dismissNotice();
    await A.toggleRec();
    expect(N.notice()).toBeNull();
    await V.recordVocals('Rage Lead');
    expect(N.notice()?.msg).toContain('is ready');
    expect(N.notice()?.msg).toContain('wired');
  });

  it('offers only sounds the engine has', async () => {
    const all = (list: ReturnType<typeof V.vocalMenu>): string[] => list.flatMap(i => (i.t === 'sub' ? all(i.items) : i.t === 'item' ? [i.label] : []));
    const labels = all(V.vocalMenu());
    // every light sound and every whole preset, + no autotune, fit to my voice, level check, microphone, and the window for a vocal that is there
    const C = await import('./vocalChain');
    expect(labels).toHaveLength(V.VOCAL_SOUNDS.length + C.VOCAL_PRESETS.length + 5);
    expect(labels).toContain('Digital Halo');
  });

  it('a gritty sound brings its saturator, and the next sound takes it away again', async () => {
    await disarm();
    const types = () => insertOf(armed()[0].insert).fx.map(f => f.type);
    await V.recordVocals('Blown-out Lead');
    await sync();
    expect(types()).toEqual(['fet', 'lyric', 'sat']);
    await V.recordVocals('Raw Shout');
    await sync();
    expect(types()).toEqual(['fet', 'sat']);
    await V.recordVocals('Rage Lead');
    await sync();
    expect(types()).toEqual(['lyric', 'fet']);
    await V.recordVocals('Blown-out Ad-lib');
    await sync();
    expect(types()).toEqual(['lyric', 'sat', 'fet']);
    // one the user has turned is theirs and stays
    const ins = insertOf(armed()[0].insert), sat = JSON.parse(JSON.stringify(ins.fx[1]));
    sat.params.drive = 21;
    await edit.commit([{ op: 'putFx', insertId: ins.id, fx: sat, index: 1 }], 'drive');
    await sync();
    await V.recordVocals(null);
    await sync();
    expect(types()).toEqual(['sat', 'fet']);
  });

  it('a whole preset goes on a recorded vocal: the take, its track and other effects stay, the order is that of a voice', async () => {
    const C = await import('./vocalChain'), vocal = armed()[0];
    const i = store.S.project.tracks.findIndex(t => t.id === vocal.id);
    await mock.importAudio({ paths: ['Vocal take 1.wav'], track: i, beat: 0 }); await sync();
    const clips = JSON.stringify(store.S.project.clips), kinds = new Set(C.SECTIONS.map(s => s.kind as string));
    const others = insertOf(vocal.insert).fx.filter(f => !kinds.has(f.type)).map(f => f.id);
    expect(V.vocalTarget()?.track.id).toBe(vocal.id);
    for (const p of C.VOCAL_PRESETS) {
      await C.applyPreset(p); await sync();
      expect(C.presetOn(insertOf(vocal.insert))?.id, p.name).toBe(p.id);
    }
    await C.applyPreset(C.VOCAL_PRESETS.find(p => p.id === 'jerk')!); await sync();
    const mineFx = insertOf(vocal.insert).fx.filter(f => kinds.has(f.type)).map(f => f.type);
    expect(mineFx).toEqual(C.SECTIONS.map(s => s.kind).filter(k => mineFx.includes(k)));
    expect(insertOf(vocal.insert).fx.map(f => f.id)).toEqual(expect.arrayContaining(others));
    expect(JSON.stringify(store.S.project.clips)).toBe(clips);
  });

  it('autotune is its own: a preset can leave it alone, and each knob reads back what it set', async () => {
    const C = await import('./vocalChain'), vocal = armed()[0], get = (n: string) => C.VOCAL_PRESETS.find(p => p.id === n)!;
    await C.applyPreset(get('rage')); await sync();
    C.setTune(C.TUNES[0].set); await sync();
    expect(C.tuneOn(C.fxOf(insertOf(vocal.insert), 'tune'))).toBe('natural');
    expect(C.keepTune()).toBe(true);
    C.setKeepTune(true);
    await C.applyPreset(get('board')); await sync(); // has no autotune of its own
    expect(C.tuneOn(C.fxOf(insertOf(vocal.insert), 'tune'))).toBe('natural');
    expect(C.presetOn(insertOf(vocal.insert), true)?.id).toBe('board');
    C.setKeepTune(false);
    await C.applyPreset(get('desert')); await sync();
    for (const s of C.SECTIONS) for (const a of [0, 0.25, 0.8]) {
      const f = C.fxOf(insertOf(vocal.insert), s.id)!;
      expect(C.amountOf(s.id, C.withAmount(s.id, f, a)), s.id).toBeCloseTo(a, 1);
    }
    C.toggleSection('echo'); await sync();
    expect(C.fxOf(insertOf(vocal.insert), 'echo')!.bypass).toBe(true);
  });

  it('AutoTune modes are separate from the voice preset and preserve key, strength and chain', async () => {
    const C = await import('./vocalChain'), E = await import('./vocalControls'), vocal=armed()[0];
    await C.applyPreset(C.VOCAL_PRESETS.find(p=>p.id==='rage')!); await sync();
    C.setTune({'tune.key':5, 'tune.scale':2, 'tune.amount':35}); await sync();
    const fxId=C.fxOf(insertOf(vocal.insert),'tune')!.id;
    for (const [id,character] of [['natural',0],['classic',0],['robot',1],['high-pitch',2],['deep-pitch',3]] as const) {
      C.setTune(C.TUNES.find(x=>x.id===id)!.set); await sync();
      const f=C.fxOf(insertOf(vocal.insert),'tune')!;
      expect(f.id).toBe(fxId); expect(C.tuneOn(f)).toBe(id);
      expect(f.params['tune.character']).toBe(character);
      expect(f.params['tune.amount']).toBe(35); expect(f.params['tune.key']).toBe(5); expect(f.params['tune.scale']).toBe(2);
      expect(insertOf(vocal.insert).fx.filter(C.isVocalTuner)).toHaveLength(1);
    }
    expect(E.parseVocalControl('switch my autotune to robot vocoder')).toEqual({section:'tune',style:'robot'});
    const change=E.suggestVocalControl(E.parseVocalControl('set autotune to normal')!);
    expect(change.after.params['tune.character']).toBe(0); expect(change.after.params['tune.amount']).toBe(35);
    C.setKeepTune(false);
  });

  it('a fitted vocal preset and independent strength never replace Lyric Clean or room expansion', async () => {
    const C = await import('./vocalChain'), { newFx } = await import('../lib/presets'), vocal = armed()[0];
    const id = store.allocId(), clean = newFx(store.S.catalog!, id, 'lyric', store.S.project.bpm);
    clean.params = { ...clean.params, mode: 4, 'clean.amount': 7.5, 'clean.breaths': 6 };
    const gate = newFx(store.S.catalog!, store.allocId(), 'gate', store.S.project.bpm);
    gate.params = { ...gate.params, ratio: 2, floor: -6 };
    await edit.commit([{ op: 'putFx', insertId: vocal.insert, fx: clean, index: 0 }, { op: 'putFx', insertId: vocal.insert, fx: gate, index: 1 }], 'adaptive repair');
    await sync();
    const savedClean = JSON.stringify(insertOf(vocal.insert).fx.find(f => f.id === id));
    const savedGate = JSON.stringify(insertOf(vocal.insert).fx.find(f => f.id === gate.id));
    await C.applyPreset(C.VOCAL_PRESETS.find(p => p.id === 'digital-halo')!); await sync();
    expect(C.fxOf(insertOf(vocal.insert), 'tune')?.id).not.toBe(id);
    expect(insertOf(vocal.insert).fx.filter(C.isVocalTuner)).toHaveLength(1);
    const tune = C.fxOf(insertOf(vocal.insert), 'tune')!;
    const changed = C.withAmount('tune', tune, .35);
    expect(changed.params['tune.amount']).toBe(35);
    expect(changed.params['tune.speed']).toBe(tune.params['tune.speed']);
    expect(changed.params['tune.formant']).toBe(tune.params['tune.formant']);
    C.setTune({ 'tune.amount': 35 }); await sync();
    expect(C.amountOf('tune', C.fxOf(insertOf(vocal.insert), 'tune')!)).toBeCloseTo(.35);
    expect(JSON.stringify(insertOf(vocal.insert).fx.find(f => f.id === id))).toBe(savedClean);
    expect(JSON.stringify(insertOf(vocal.insert).fx.find(f => f.id === gate.id))).toBe(savedGate);
  });

  it('the local engineer measures a selected take, previews an original artist-style recipe and applies it once', async () => {
    const E = await import('./vocalAssistant'), C = await import('./vocalChain'), vocal = armed()[0];
    const index = store.S.project.tracks.findIndex(t => t.id === vocal.id);
    await mock.importAudio({ paths: ['Vocal take 1.wav'], track: index, beat: 0 }); await sync();
    const before = JSON.stringify(store.S.project.clips), oldFx = JSON.stringify(insertOf(vocal.insert).fx);
    expect(E.styleForQuery('Give me a 2hollis-type sound')?.id).toBe('digital-halo');
    const planned = await E.suggestVocal('2hollis type vocal');
    expect(planned.trackId).toBe(vocal.id); expect(planned.plan.chain[0].type).toBe('lyric');
    expect(JSON.stringify(insertOf(vocal.insert).fx)).toBe(oldFx);
    const refined = E.refineSuggestion(planned, 'more robotic')!;
    expect(refined.plan).toBe(planned.plan); expect(refined.preset.tune?.['tune.amount']).toBe(100);
    expect(await E.applyVocalSuggestion(refined)).toBe(true); await sync();
    expect(JSON.stringify(store.S.project.clips)).toBe(before);
    expect(insertOf(vocal.insert).fx.some(f => f.type === 'lyric' && f.params.mode === 4)).toBe(true);
    expect(insertOf(vocal.insert).fx.filter(C.isVocalTuner)).toHaveLength(1);
    expect(insertOf(vocal.insert).fx.some(f => f.type === 'delay')).toBe(true);
    expect(insertOf(vocal.insert).fx.at(-1)?.type).toBe('limit');
    const saved = JSON.stringify(insertOf(vocal.insert).fx);
    expect(await E.applyVocalSuggestion(refined)).toBe(false); await sync();
    expect(JSON.stringify(insertOf(vocal.insert).fx)).toBe(saved);
  });

  it('explicit spoken or typed amounts edit only the selected effect, with a guarded one-step preview', async () => {
    const C=await import('./vocalChain'), E=await import('./vocalControls'), vocal=armed()[0];
    const preset=C.VOCAL_PRESETS.find(p=>p.id==='digital-halo')!;
    await C.applyPreset(preset);await sync();
    const before=JSON.stringify(insertOf(vocal.insert).fx);
    const request=E.parseVocalControl('Can you set my autotune strength to 35 percent please')!;
    expect(request).toEqual({section:'tune',percent:35});
    expect(()=>E.parseVocalControl('set pitch correction to 135%')).toThrow();
    const p=E.suggestVocalControl(request);
    expect(JSON.stringify(insertOf(vocal.insert).fx)).toBe(before);
    const old=C.fxOf(insertOf(vocal.insert),'tune')!;
    expect(await E.applyVocalControl(p)).toBe(true);await sync();
    const tune=C.fxOf(insertOf(vocal.insert),'tune')!;
    expect(tune.params['tune.amount']).toBe(35);
    expect(tune.params['tune.speed']).toBe(old.params['tune.speed']);
    expect(insertOf(vocal.insert).fx.filter(f=>f.id!==tune.id)).toEqual(JSON.parse(before).filter((f:any)=>f.id!==tune.id));
    expect(await E.applyVocalControl(p)).toBe(false);
    const mute=E.suggestVocalControl(E.parseVocalControl('turn off my autotune')!);
    expect(await E.applyVocalControl(mute)).toBe(true);await sync();
    expect(C.fxOf(insertOf(vocal.insert),'tune')!.bypass).toBe(true);
  });

  it('a second sound on an empty armed track does not reach the recorded one, and any vocal can be picked', async () => {
    const C = await import('./vocalChain'), vocal = armed()[0], i = store.S.project.tracks.findIndex(t => t.id === vocal.id);
    await mock.importAudio({ paths: ['Vocal take 1.wav'], track: i, beat: 0 }); await sync();
    const before = JSON.stringify(insertOf(vocal.insert).fx);
    await V.recordWith(C.VOCAL_PRESETS[0]); await sync();
    const made = armed()[0];
    expect(made.id).not.toBe(vocal.id);
    expect(C.presetOn(insertOf(made.insert))?.id).toBe(C.VOCAL_PRESETS[0].id);
    expect(JSON.stringify(insertOf(vocal.insert).fx)).toBe(before);
    V.pickVocal(made.id); expect(V.vocalTarget()?.track.id).toBe(made.id);
    V.pickVocal(vocal.id); expect(V.vocalTarget()?.track.id).toBe(vocal.id);
    V.pickVocal(null);
  });
});

describe('reviewed Studio Engineer tracking commands', () => {
  const planner=()=>import('./studioPlanner');
  it('prepares separate lead and ad-lib lanes, without starting capture, and one Undo restores the project', async()=>{
    const before=JSON.parse(JSON.stringify(store.S.project));
    const transport=vi.spyOn(mock,'transportSet');
    const play=vi.spyOn(mock,'transportPlay');
    const {localPlan}=await planner();
    const plan=localPlan('Set up lead and ad-libs',[])!;
    expect(plan.run).toBeTypeOf('function');
    expect(store.S.project.tracks).toEqual(before.tracks);
    expect(transport).not.toHaveBeenCalled();
    await plan.run!();await sync();
    const lead=store.S.project.tracks.find(t=>t.name==='Vocal Lead')!;
    const adlib=store.S.project.tracks.find(t=>t.name==='Vocal Ad-lib')!;
    expect(lead.insert).not.toBe(adlib.insert);
    expect(lead.arm||adlib.arm).toBe(false);
    expect(insertOf(lead.insert).fx.some(f=>f.type==='lyric')).toBe(true);
    expect(insertOf(adlib.insert).fx.some(f=>f.type==='lyric')).toBe(true);
    expect(transport).not.toHaveBeenCalled();
    expect(play).not.toHaveBeenCalled();
    await A.undo();await sync();
    expect(store.S.project.tracks).toEqual(before.tracks);
    expect(store.S.project.inserts).toEqual(before.inserts);
  });
  it('arms a prepared role silently, then starts the explicitly armed lane', async()=>{
    const {localPlan}=await planner();
    await localPlan('prepare lead and separate adlibs',[])!.run!();await sync();
    const transport=vi.spyOn(mock,'transportSet');
    await localPlan('select adlibs',[])!.run!();
    await localPlan('arm adlibs',[])!.run!();await sync();
    expect(armed().map(t=>t.name)).toEqual(['Vocal Ad-lib']);
    expect(transport).not.toHaveBeenCalled();
    expect((await mock.getState()).transport).toMatchObject({playing:false,rec:false,monitor:false});
    await localPlan('start recording',[])!.run!();await sync();
    expect((await mock.getState()).transport).toMatchObject({playing:true,rec:true,monitor:true});
    await localPlan('stop recording',[])!.run!();await sync();
  });
  it('records the explicitly named role after Apply, then typed Stop releases input', async()=>{
    const {localPlan}=await planner();
    await localPlan('prepare lead and adlibs',[])!.run!();await sync();
    const lead=store.S.project.tracks.find(t=>t.name==='Vocal Lead')!;
    const ad=store.S.project.tracks.find(t=>t.name==='Vocal Ad-lib')!;
    const play=vi.spyOn(mock,'transportPlay');
    const plan=localPlan('record ad-libs',[])!;
    expect(play).not.toHaveBeenCalled();
    expect((await mock.getState()).transport.rec).toBe(false);
    await plan.run!();await sync();
    expect(armed().map(t=>t.id)).toEqual([ad.id]);
    expect(armed()[0].id).not.toBe(lead.id);
    expect((await mock.getState()).transport).toMatchObject({playing:true,rec:true,recAudio:true,recSource:-1,monitor:true});
    expect((await import('./vocalPtt')).pttTransportBlocked()).toBe(true);
    await localPlan('Stop recording',[])!.run!();await sync();
    expect((await mock.getState()).transport).toMatchObject({playing:false,rec:false,monitor:false});
  });
  it('a retake creates a new routed lane and preserves the earlier clip', async()=>{
    const {localPlan}=await planner();
    await localPlan('prepare lead',[])!.run!();await sync();
    const track=store.S.project.tracks.findIndex(t=>t.name==='Vocal Lead');
    const clip={...JSON.parse(JSON.stringify(store.S.project.clips[0])),id:store.allocId(),track};
    await edit.commit([{op:'putClips',clips:[clip]}],'prior take');await sync();
    expect(()=>localPlan('record lead',[])).toThrow('contains audio');
    await localPlan('retake lead',[])!.run!();await sync();
    expect(armed().map(t=>t.name)).toEqual(['Vocal Lead take 2']);
    expect(store.S.project.clips.find(c=>c.id===clip.id)).toEqual(clip);
    await localPlan('stop recording',[])!.run!();await sync();
  });
  it('does not start when the microphone failed or a stale project plan is applied', async()=>{
    const {localPlan}=await planner();
    const old=localPlan('record lead',[])!;
    await edit.commit([{op:'setBpm',bpm:132}],'change tempo');await sync();
    await expect(old.run!()).rejects.toThrow('changed');
    const status=await mock.audioGetConfig();
    vi.spyOn(mock,'audioGetConfig').mockResolvedValueOnce({...status,inputChannels:0,inputError:'device disappeared'});
    const play=vi.spyOn(mock,'transportPlay');
    await expect(localPlan('record lead',[])!.run!()).rejects.toThrow('could not be enabled');
    expect(play).not.toHaveBeenCalled();
    expect((await mock.getState()).transport).toMatchObject({playing:false,rec:false,monitor:false});
  });
});

describe('Cloudglass original airy-vocal recipe',()=>{
  it('resolves the Summrs reference to an original preset without capture, edits independent pitch and preserves the raw take',async()=>{
    const C=await import('./vocalChain'), E=await import('./vocalAssistant'), P=await import('./studioPlanner');
    const preset=E.styleForQuery('Make a Summrs-inspired vocal preset')!;
    expect(preset.id).toBe('cloudglass');
    expect(E.styleForQuery('pluggnb vocals')?.id).toBe(preset.id);
    expect(preset.name).toBe('Cloudglass');
    const play=vi.spyOn(mock,'transportPlay'), transport=vi.spyOn(mock,'transportSet');
    const before=JSON.stringify(store.S.project);
    const plan=P.localPlan('Make a Summrs-inspired vocal preset',[])!;
    expect(plan.answer).toContain('No recording or microphone required');
    expect(JSON.stringify(store.S.project)).toBe(before);
    await plan.run!();await sync();
    const track=store.S.project.tracks.find(t=>t.name==='Vocals · Cloudglass')!;
    expect(track.arm).toBe(false);
    const chain=insertOf(track.insert).fx;
    expect(chain.map(f=>f.type)).toEqual(['deess','lyric','fet','sat','eq','limit','chorus','delay','reverb']);
    const tune=chain[1], next=C.withAmount('tune',tune,.35);
    expect(tune.params).toMatchObject({'tune.speed':4,'tune.amount':92,'tune.key':0,'tune.scale':0});
    expect(next.params).toEqual({...tune.params,'tune.amount':35});
    expect(chain[2].params.mix).toBe(78);
    expect(chain[3].params.mix).toBe(28);
    expect(chain[7].params).toMatchObject({beats:.75,duck:8,mix:12});
    expect(chain[8].params).toMatchObject({pre:32,duck:8,mix:14});
    expect(play).not.toHaveBeenCalled();expect(transport).not.toHaveBeenCalled();
  });
  it('uses different compatible VoiceFit values while preserving distinct tone controls',async()=>{
    const W=await import('./voices'), C=await import('./vocalChain');
    const p=C.VOCAL_PRESETS.find(x=>x.id==='cloudglass')!;
    const base={name:'Fitted voice A',peakDb:-9,voiceDb:-21,roomDb:-58,lowNote:45,highNote:58,lowCutHz:82,compIn:9.5,compOut:-3.2,deessThr:-14};
    W.saveVoice(base);
    const a=C.sectionFx(p,'punch',1)!, cleanA=C.sectionFx(p,'clean',3)!;
    W.saveVoice({...base,name:'Fitted voice B',compIn:17,compOut:-6.0,deessThr:-18});
    const b=C.sectionFx(p,'punch',2)!,cleanB=C.sectionFx(p,'clean',4)!;
    expect(a.params.input).toBe(11);expect(b.params.input).toBe(18.5);
    expect(a.params.output).not.toBe(b.params.output);
    expect(a.params.mix).toBe(b.params.mix);
    expect(cleanA.params.thr).toBe(-14);expect(cleanB.params.thr).toBe(-18);
  });
  it('retains measured dynamics and measured key when fitting a recorded voice, and overlays the creative treatment',async()=>{
    const C=await import('./vocalChain'), E=await import('./vocalAssistant');
    const vocal=armed()[0],index=store.S.project.tracks.findIndex(t=>t.id===vocal.id);
    await mock.importAudio({paths:['Isolated voice test.wav'],track:index,beat:0});await sync();
    const suggestion=await E.suggestVocal('Fit my voice to a Summrs-inspired sound');
    expect(suggestion.preset.id).toBe('cloudglass');
    const before=JSON.stringify(store.S.project.clips);
    expect(await E.applyVocalSuggestion(suggestion)).toBe(true);await sync();
    expect(JSON.stringify(store.S.project.clips)).toBe(before);
    const chain=insertOf(vocal.insert).fx;
    expect(chain.some(f=>f.type==='lyric'&&f.params.mode===4)).toBe(true);
    const measuredTune=suggestion.plan.chain.find(f=>f.type==='tune')!;
    const tune=chain.find(C.isVocalTuner)!;
    if(measuredTune.enabled){
      expect(tune.params['tune.key']).toBe((measuredTune.params.key??0)+1);
      expect(tune.params['tune.scale']).toBe((measuredTune.params.scale??0)+1);
      expect(tune.params['tune.amount']).toBe(92);
    }else expect(tune.bypass).toBe(true);
    expect(chain.find(f=>f.type==='sat')!.params.mix).toBe(28);
    expect(chain.at(-1)?.type).toBe('limit');
  });
});
