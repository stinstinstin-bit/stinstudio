import { describe, expect, it, vi } from 'vitest';
import { createLessonPlayer, LESSON_IDS, lessonSamples, LESSON_SECONDS } from './lessonAudio';
function level(a:Float32Array){let sum=0,max=0;for(const x of a){sum+=x*x;max=Math.max(max,Math.abs(x));}return {rms:Math.sqrt(sum/a.length),max};}
describe('production lesson listening exercises',()=>{
 for(const id of LESSON_IDS)it(id+' has distinct, finite and bounded A/B examples',()=>{
  const [a]=lessonSamples(id,'a',16000),[b]=lessonSamples(id,'b',16000);
  expect(a.length).toBe(LESSON_SECONDS*16000);expect(b.length).toBe(a.length);
  expect(a.every(Number.isFinite)&&b.every(Number.isFinite)).toBe(true);
  expect(level(a).max).toBeLessThanOrEqual(.220001);expect(level(b).max).toBeLessThanOrEqual(.220001);
  expect(Math.abs(a[0])).toBe(0);expect(Math.abs(b[0])).toBe(0);
  expect(Math.abs(a[a.length-1])).toBeLessThan(.001);expect(Math.abs(b[b.length-1])).toBeLessThan(.001);
  let diff=0;for(let i=0;i<a.length;i++)diff+=Math.abs(a[i]-b[i]);expect(diff/a.length).toBeGreaterThan(.003);
 });
 it('matches level for timbre comparisons without clipping',()=>{
  for(const id of LESSON_IDS.filter(x=>x!=='monitor'&&x!=='mono')){
   const rms=(s:ReturnType<typeof lessonSamples>)=>Math.sqrt((level(s[0]).rms**2+level(s[1]).rms**2)/2);const a=rms(lessonSamples(id,'a',44100)),b=rms(lessonSamples(id,'b',44100));
   expect(Math.abs(20*Math.log10(a/b)),id).toBeLessThan(1.25);
  }
 });
 it('preserves the audible level difference in monitoring and mono cancellation',()=>{
  for(const id of ['monitor','mono'] as const){
   const a=level(lessonSamples(id,'a',16000)[0]).rms,b=level(lessonSamples(id,'b',16000)[0]).rms;
   expect(id==='monitor'?a/b:b/a).toBeGreaterThan(1.9);
  }
 });
 it('stereo layering and delays introduce real side energy rather than polarity inversion',()=>{
  for(const id of ['width','echo'] as const){
   const [aL,aR]=lessonSamples(id,'a',16000),[bL,bR]=lessonSamples(id,'b',16000);
   expect(aL.every((x,i)=>x===aR[i])).toBe(true);
   let side=0,mid=0;for(let i=0;i<bL.length;i++){side+=(bL[i]-bR[i])**2;mid+=(bL[i]+bR[i])**2;}
   expect(side).toBeGreaterThan(.1);expect(mid).toBeGreaterThan(side);
  }
 });
 it('refuses unsafe sample rates and never starts when transport is busy',async()=>{
  expect(()=>lessonSamples('gain','a',NaN)).toThrow();
  const s=vi.fn(),player=createLessonPlayer(s,()=>true);
  expect(await player.play('gain','a')).toBe(false);expect(s).toHaveBeenLastCalledWith(null);player.close();
 });
});
