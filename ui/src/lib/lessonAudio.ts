// Original, bounded synthetic ear-training signals. No project, recording, sample library,
// or native engine state is read or changed. A and B are intentionally short lab examples.
export const LESSON_IDS = ['gain', 'mask', 'monitor', 'duck', 'mono', 'crush'] as const;
export type LessonId = typeof LESSON_IDS[number];
export type LessonSide = 'a' | 'b';
export const LESSON_SECONDS = 3.2;
const TAU = Math.PI * 2;
const sine = (hz: number, t: number) => Math.sin(TAU * hz * t);
const buzz = (hz: number, t: number) => (sine(hz,t) + .42*sine(hz*2,t) + .21*sine(hz*3,t) + .11*sine(hz*5,t))/1.74;
const bound = (v: number) => Math.max(-1, Math.min(1, v));
const edge = (t: number, length: number) => Math.max(0, Math.min(1, t/.025, (length-t)/.045));
export function lessonSamples(id: LessonId, side: LessonSide, sampleRate = 44100): [Float32Array, Float32Array] {
  if (!Number.isFinite(sampleRate) || sampleRate < 8000 || sampleRate > 192000) throw new RangeError('Unsupported sample rate');
  const n = Math.floor(LESSON_SECONDS * sampleRate), left = new Float32Array(n), right = new Float32Array(n);
  let held=0, until=0, sum=0, max=0;
  for (let i=0; i<n; i++) {
    const t=i/sampleRate, beat=t%.4, kick=.44*Math.sin(TAU*(51*beat+60*.026*(1-Math.exp(-beat/.026))))*Math.exp(-beat/.052);
    const bass=.35*buzz(110,t), mid=.42*buzz(220,t), bed=.075*sine(330,t);
    let l=0,r=0;
    switch (id) {
      case 'gain': { const signal = .82*buzz(147,t)+.6*buzz(220,t); l=r=side==='a'?bound(signal*2.5):signal*.52; break; }
      case 'mask': l=r=bass+(.43*buzz(side==='a'?116.54:349.23,t)); break;
      case 'monitor': l=r=(kick+mid)*(side==='a'?.82:.35); break;
      case 'duck': l=r=kick+bass*(side==='b'?(1-.86*Math.exp(-beat/.065)):1); break;
      // Compare explicitly monitored mono sums. A cancels an opposite-polarity layer;
      // B uses matching polarity. The quiet common reference tone stays audible.
      case 'mono': { const a=mid+bed,b=(side==='a'?-mid:mid)+bed; l=r=(a+b)/2; break; }
      case 'crush': {
        const x = .48*buzz(294,t)+.30*buzz(440,t)+kick*.28;
        const phase=t%.8;
        const rate=side==='a'?sampleRate:18000*Math.pow(450/18000,Math.min(1,phase/.62));
        if(i>=until){held=x;until=i+Math.max(1,Math.floor(sampleRate/rate));}
        l=r=side==='a'?x:held;break;
      }
    }
    const fade=edge(t,LESSON_SECONDS);
    left[i]=l*fade;right[i]=r*fade;sum+=(left[i]**2+right[i]**2)/2;max=Math.max(max,Math.abs(left[i]),Math.abs(right[i]));
  }
  // Match RMS for comparisons of timbre, not demonstrations whose lesson is level/cancellation.
  const target = id==='monitor'||id==='mono' ? .2 : Math.min(.070/Math.max(1e-8,Math.sqrt(sum/n)),.22/Math.max(1e-8,max));
  const scale=Math.min(target,.22/Math.max(1e-8,max));
  for(let i=0;i<n;i++){left[i]*=scale;right[i]*=scale;}
  return [left,right];
}
export function createLessonPlayer(status: (playing: LessonSide | null) => void, blocked: () => boolean) {
  let ctx: AudioContext | null=null, source: AudioBufferSourceNode | null=null, token=0;
  function stop() {
    token++;
    if(source){try{source.stop();}catch{}source.disconnect();source=null;}
    status(null);
  }
  async function play(id:LessonId, side:LessonSide):Promise<boolean>{
    stop(); if(blocked()) return false;
    const request=token;
    try{
      const c=ctx??new AudioContext();ctx=c;
      await c.resume();
      if(request!==token||blocked()||c!==ctx||c.state!=='running')return false;
      const signals=lessonSamples(id,side,c.sampleRate), buf=c.createBuffer(2,signals[0].length,c.sampleRate);
      for(let i=0;i<2;i++)buf.getChannelData(i).set(signals[i]);
      const s=c.createBufferSource();s.buffer=buf;s.connect(c.destination);source=s;
      s.onended=()=>{if(source===s){source=null;s.disconnect();status(null);}};
      s.start();status(side);return true;
    }catch{if(request===token)stop();return false;}
  }
  function close(){stop();const c=ctx;ctx=null;if(c&&c.state!=='closed')void c.close().catch(()=>{});}
  return {play,stop,close};
}
