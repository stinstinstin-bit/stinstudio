import {beforeEach,expect,it,vi} from 'vitest';
import type {AudioStatus} from '../api/types';
import type {Voice} from './voices';
const fitted:Voice={name:'My booth',peakDb:-9,voiceDb:-21,roomDb:-58,lowNote:45,highNote:58,lowCutHz:82,compIn:9.5,compOut:-3.2,deessThr:-14,setup:{host:'coreaudio',actualHost:'coreaudio',selectedInput:'Interface',actualInput:'Interface',inputChannel:0,inputRate:48000,projectRate:44100}};
const status={running:true,host:'coreaudio',actualHost:'coreaudio',input:'Interface',actualInput:'Interface',inputChannel:0,actualInputRate:48000,actualRate:44100} as AudioStatus;
const disk=new Map<string,string>();
beforeEach(()=>{vi.resetModules();disk.clear();vi.stubGlobal('localStorage',{getItem:(k:string)=>disk.get(k)??null,setItem:(k:string,v:string)=>disk.set(k,v)});});
it('compares measured name, driver, channel and native rate without guessing a system-default input',async()=>{
 const {setupCompatibility}=await import('./voices');
 expect(setupCompatibility(fitted,status)).toBe('match');
 expect(setupCompatibility(fitted,{...status,input:null,actualInput:null})).toBe('unknown');
 expect(setupCompatibility(fitted,{...status,actualInput:null,actualInputRate:null})).toBe('match');
 expect(setupCompatibility(fitted,{...status,inputChannel:1})).toBe('mismatch');
 expect(setupCompatibility(fitted,{...status,actualInputRate:44100})).toBe('mismatch');
 expect(setupCompatibility(fitted,{...status,actualHost:'asio'})).toBe('mismatch');
 expect(setupCompatibility(fitted,{...status,actualInput:'iPhone'})).toBe('mismatch');
 expect(setupCompatibility({...fitted,setup:undefined},status)).toBe('unknown');
});
it('keeps the selected profile but stops automatic reuse on a different setup until deliberate selection',async()=>{
 const W=await import('./voices'),A=await import('./audioWatch');
 let publish!:(s:AudioStatus)=>void;
 await A.watchAudio(async()=>status,async(cb)=>{publish=cb;return ()=>{};},()=>{});
 W.saveVoice(fitted);expect(W.voiceForSetup()?.name).toBe(fitted.name);
 const other={...status,input:'iPhone',actualInput:'iPhone'};publish(other);
 expect(W.voice()?.name).toBe(fitted.name);expect(W.voiceForSetup()).toBeNull();
 W.useVoice(fitted.name);expect(W.voiceForSetup()?.name).toBe(fitted.name);
 publish({...other,inputChannel:1});expect(W.voiceForSetup()).toBeNull();
 publish(status);expect(W.voiceForSetup()?.name).toBe(fitted.name);
 expect(W.voices()).toHaveLength(1);expect(JSON.parse(disk.get('wave.voices')!).list[0].setup).toEqual(fitted.setup);
});
it('loads an earlier profile without assuming identity, and only a deliberate choice enables it',async()=>{
 const legacy={...fitted,setup:undefined}; disk.set('wave.voices',JSON.stringify({list:[legacy],use:legacy.name}));
 const W=await import('./voices');expect(W.voice()?.name).toBe(legacy.name);expect(W.voiceForSetup()).toBeNull();
 W.useVoice(legacy.name);expect(W.voiceForSetup()?.name).toBe(legacy.name);
});
