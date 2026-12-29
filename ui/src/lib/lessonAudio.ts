// Original, bounded synthetic ear-training signals. No project, recording, sample library,
// or native engine state is read or changed. A and B are intentionally short lab examples.
export const LESSON_IDS = ['gain', 'mask', 'monitor', 'duck', 'mono', 'crush', 'swing', 'chop', 'sweep', 'harmonics', 'glide', 'echo', 'parallel', 'width', 'space', 'envelope'] as const;
export type LessonId = typeof LESSON_IDS[number];
export type LessonSide = 'a' | 'b';
export const LESSON_SECONDS = 3.2;
const TAU = Math.PI * 2;
const sine = (hz: number, t: number) => Math.sin(TAU * hz * t);
const buzz = (hz: number, t: number) => (sine(hz,t) + .42*sine(hz*2,t) + .21*sine(hz*3,t) + .11*sine(hz*5,t))/1.74;
const decay = (t: number, length: number) => t < 0 || t > length ? 0 : Math.min(1,t/.004)*Math.exp(-5*t/length)*Math.min(1,(length-t)/.012);
const hit = (t:number, hz:number, length:number) => buzz(hz,t)*decay(t,length);
const noise = (i:number) => ((Math.imul(i+17,1664525)>>>8)%65536)/32768-1;
const bound = (v: number) => Math.max(-1, Math.min(1, v));
const edge = (t: number, length: number) => Math.max(0, Math.min(1, t/.025, (length-t)/.045));
function rawLesson(id: LessonId, side: LessonSide, sampleRate: number) {
  if (!Number.isFinite(sampleRate) || sampleRate < 8000 || sampleRate > 192000) throw new RangeError('Unsupported sample rate');
  const n = Math.floor(LESSON_SECONDS * sampleRate), left = new Float32Array(n), right = new Float32Array(n);
  let held=0, until=0, sum=0, max=0, filter=0, compressor=0;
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
      case 'swing': {
        // Same kick and snare, only off-beat hats move; no sampled loop.
        const step=.2, off=side==='b'?.055:0;
        const hatTime=t-Math.floor(t/step)*step-(Math.floor(t/step)%2?off:0);
        const h=.24*noise(i)*decay(hatTime,.12);
        const back=(t+.4)%.8;
        l=r=kick*.8+h+.19*noise(i)*decay(back,.16);break;
      }
      case 'chop': {
        // Reorder four isolated original fragments, not a recognizable phrase.
        const slot=Math.floor(t/.4)%4, local=t%.4;
        const fragment=(side==='a'?[0,1,2,3]:[0,2,1,0])[slot];
        l=r=.42*hit(local,[196,293,247,164][fragment],.38)+kick*.19;break;
      }
      case 'sweep': {
        const raw=.65*buzz(146.83,t)+.25*buzz(293.66,t);
        const cutoff=side==='a'?520:140*Math.pow(28,(t%.8)/.8);
        const a=1-Math.exp(-TAU*cutoff/sampleRate);
        filter+=a*(raw-filter);l=r=filter*.8+kick*.2;break;
      }
      case 'harmonics': {
        // Long low bass: added upper harmonics are audible on restricted speakers.
        const p=t%.8, env=decay(p,.79);
        const sub=sine(55,p);
        l=r=.58*env*(side==='a'?sub:(sub+.32*sine(110,p)+.19*sine(165,p)+.10*sine(275,p))/1.61);break;
      }
      case 'glide': {
        // Continuous phase from the integral of a linear pitch ramp.
        const p=t%.8, start=55, end=73.42, d=.12, q=Math.min(p,d);
        const phase=side==='a'?end*p:start*q+(end-start)*q*q/(2*d)+end*(p-q);
        l=r=.67*Math.sin(TAU*phase)*decay(p,.76);break;
      }
      case 'echo': {
        const phrase=(x:number)=>{if(x<0)return 0;const p=x%1.2;return buzz(261.63,p)*Math.min(1,p/.012)*Math.max(0,Math.min(1,(.30-p)/.08));};
        const dry=phrase(t);
        const a=side==='b'?.55*phrase(t-.29)+.30*phrase(t-.58)+.17*phrase(t-.87):0;
        const b=side==='b'?.45*phrase(t-.435)+.26*phrase(t-.725)+.15*phrase(t-1.015):0;
        l=.58*(dry+a);r=.58*(dry+b);break;
      }
      case 'parallel': {
        const p=t%.4, raw=hit(p,170,.32)*.85 + noise(i)*decay(p,.23)*.24;
        compressor+=((Math.abs(raw)>compressor?.12:.006)*(Math.abs(raw)-compressor));
        const wet=raw*Math.min(1,.12/Math.max(.12,compressor));
        l=r=side==='a'?raw:.62*raw+1.5*wet;break;
      }
      case 'width': {
        const p=t%.8, env=decay(p,.76), lead=.45*buzz(196,t)*env;
        const a=.14*buzz(196.8,t)*env, b=.14*buzz(195.2,t)*env;
        l=side==='a'?lead+(a+b)/2:lead+a;r=side==='a'?l:lead+b;break;
      }
      case 'space': {
        // Keep anchor unchanged; replace one dense section with deliberate rests.
        const busy=side==='a'||t%1.6<.8;
        const stabs=.28*hit(t%.2,392,.18);
        l=r=kick*.85+.23*hit(t%.8,98,.76)+(busy?stabs:0);break;
      }
      case 'envelope': {
        const p=t%.8, a=side==='a'?.015:.19, release=side==='a'?.14:.32;
        const e=Math.min(1,p/a)*Math.max(0,Math.min(1,(.8-p)/release));
        l=r=.50*buzz(220,t)*e;break;
      }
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
  return {left,right,rms:Math.sqrt(sum/n),max};
}
export function lessonSamples(id: LessonId, side: LessonSide, sampleRate=44100):[Float32Array,Float32Array] {
  const {left,right,rms,max}=rawLesson(id,side,sampleRate);
  // Both sides share a target constrained by the quieter permissible RMS of either
  // crest factor. Monitor and mono exercises intentionally retain level differences.
  let scale:number;
  if(id==='monitor'||id==='mono') scale=Math.min(.2,.22/Math.max(1e-8,max));
  else if(LESSON_IDS.indexOf(id)<6) scale=Math.min(.070/Math.max(1e-8,rms),.22/Math.max(1e-8,max));
  else {
    const other=rawLesson(id,side==='a'?'b':'a',sampleRate);
    const target=Math.min(.040,.22*rms/Math.max(1e-8,max),.22*other.rms/Math.max(1e-8,other.max));
    scale=target/Math.max(1e-8,rms);
  }
  for(let i=0;i<left.length;i++){left[i]*=scale;right[i]*=scale;}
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
