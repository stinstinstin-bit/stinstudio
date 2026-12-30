import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createRecordStoreAudio, RECORD_SHOP_SOURCES, ROOM_AUDIO } from './recordStoreAudio';
class FakeGain { gain={value:0,linearRampToValueAtTime:vi.fn(),cancelScheduledValues:vi.fn(),setValueAtTime:vi.fn()};connect=vi.fn(()=>this);disconnect=vi.fn(); }
class FakeSource { buffer:unknown=null;loop=false;onended: (()=>void)|null=null;connect=vi.fn(()=>new FakeGain());disconnect=vi.fn();start=vi.fn();stop=vi.fn(); }
class FakeContext {
 static all:FakeContext[]=[];static initialState='running';state=FakeContext.initialState;currentTime=0;destination={};sources:FakeSource[]=[];gains:FakeGain[]=[];
 constructor(){FakeContext.all.push(this);}
 resume=vi.fn(async()=>{this.state='running';});close=vi.fn(async()=>{this.state='closed';});decodeAudioData=vi.fn(async()=>({}));
 createGain(){const g=new FakeGain();this.gains.push(g);return g;}
 createBufferSource(){const s=new FakeSource();this.sources.push(s);return s;}
}
beforeEach(()=>{vi.useFakeTimers();FakeContext.all=[];FakeContext.initialState='running';vi.stubGlobal('AudioContext',FakeContext);vi.stubGlobal('fetch',vi.fn(async()=>({ok:true,arrayBuffer:async()=>new ArrayBuffer(4)})));});
afterEach(()=>{vi.useRealTimers();vi.unstubAllGlobals();});
describe('quiet edition foley',()=>{
 it('has one unique cue per edition, and is silent before enable',()=>{
  expect(Object.keys(RECORD_SHOP_SOURCES).sort()).toEqual(['afterdark','burnt','candy','cherry','cobalt','dark','gold','light','lime','press']);
  expect(new Set(Object.values(RECORD_SHOP_SOURCES)).size).toBe(10);
  const sound=createRecordStoreAudio();sound.play('candy');expect(FakeContext.all).toHaveLength(0);sound.close();
 });
 it('attempts allowed startup automatically and defers a blocked context to a gesture',async()=>{
  const active=createRecordStoreAudio();expect(await active.enable(false)).toBe(true);expect(FakeContext.all[0].resume).not.toHaveBeenCalled();active.close();
  FakeContext.initialState='suspended';const blocked=createRecordStoreAudio();expect(await blocked.enable(false)).toBe(false);
  const c=FakeContext.all[1];expect(c.resume).not.toHaveBeenCalled();blocked.play('gold');await vi.advanceTimersByTimeAsync(500);expect(c.sources).toHaveLength(0);
  expect(await blocked.enable(true)).toBe(true);expect(c.resume).toHaveBeenCalledOnce();blocked.play('gold');await vi.advanceTimersByTimeAsync(ROOM_AUDIO.dwellMs);expect(c.sources).toHaveLength(1);blocked.close();
 });
 it('starts no loop, uses exact calibrated asset level, cancels passing hovers and fades the old cue',async()=>{
  const sound=createRecordStoreAudio();expect(await sound.enable()).toBe(true);const c=FakeContext.all[0];expect(c.sources).toHaveLength(0);
  expect(c.gains[0].gain.value).toBe(ROOM_AUDIO.master);expect(await sound.enable()).toBe(true);expect(c.gains).toHaveLength(1);
  sound.play('candy');await vi.advanceTimersByTimeAsync(50);sound.play('gold');await vi.advanceTimersByTimeAsync(50);sound.cancelPending();await vi.advanceTimersByTimeAsync(500);expect(c.sources).toHaveLength(0);
  sound.play('press');await vi.advanceTimersByTimeAsync(ROOM_AUDIO.dwellMs);expect(c.sources).toHaveLength(1);expect(c.sources[0].loop).toBe(false);expect(c.gains[1].gain.value).toBe(ROOM_AUDIO.cue);
  sound.play('dark');await vi.advanceTimersByTimeAsync(ROOM_AUDIO.dwellMs);expect(c.sources).toHaveLength(1);
  c.currentTime=.5;sound.play('cobalt');await vi.advanceTimersByTimeAsync(ROOM_AUDIO.dwellMs);expect(c.sources).toHaveLength(2);expect(c.sources[0].stop).toHaveBeenCalled();expect(c.gains[1].gain.linearRampToValueAtTime).toHaveBeenCalledWith(0,.525);
  sound.play('lime');sound.close();await vi.advanceTimersByTimeAsync(500);expect(c.sources).toHaveLength(2);expect(c.sources[1].stop).toHaveBeenCalled();expect(c.close).toHaveBeenCalledOnce();
 });
 it('does not emit any sound when disabled during startup',async()=>{
  const sound=createRecordStoreAudio();const result=sound.enable();sound.close();expect(await result).toBe(false);expect(FakeContext.all[0].sources).toHaveLength(0);
 });
 it('can re-enable after closing without replaying a stale hover',async()=>{
  const sound=createRecordStoreAudio();await sound.enable();sound.play('gold');sound.close();await sound.enable();await vi.advanceTimersByTimeAsync(500);expect(FakeContext.all).toHaveLength(2);expect(FakeContext.all[1].sources).toHaveLength(0);sound.close();
 });
});
