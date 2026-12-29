// Opt-in genuine field recordings; identifiable source and edit notices are bundled beside the media.
// The context and its single looping room sound exist only while the opening chooser is active.
import type { ThemeDef } from './theme';
import room from '../assets/record-shop-audio/record-crate-room.wav';
import sleeve from '../assets/record-shop-audio/sleeve-flip.wav';
import sleeve2 from '../assets/record-shop-audio/second-sleeve.wav';
import candy from '../assets/record-shop-audio/wrapper.wav';
import page from '../assets/record-shop-audio/turn-page.wav';
import paper from '../assets/record-shop-audio/paper-slide.wav';
export const RECORD_SHOP_SOURCES={room,sleeve,sleeve2,candy,page,paper} as const;
type SoundId=keyof typeof RECORD_SHOP_SOURCES;
const cues:Partial<Record<ThemeDef['id'],SoundId>>={dark:'sleeve',light:'sleeve2',burnt:'sleeve2',candy:'candy',press:'page',cobalt:'paper',cherry:'sleeve',gold:'sleeve2'};
export const RECORD_SHOP_CREDIT='Recorded by Fredrik Johansson / Work With Sounds — CC BY 4.0; edited. See audio credits.';
export function createRecordStoreAudio(){
 let ctx:AudioContext|null=null,master:GainNode|null=null,bed:AudioBufferSourceNode|null=null,voice:AudioBufferSourceNode|null=null,voiceGain:GainNode|null=null,serial=0,last=-Infinity;
 const cache=new Map<SoundId,AudioBuffer>(),pending=new Map<SoundId,Promise<AudioBuffer>>();
 async function load(c:AudioContext,id:SoundId){
  const existing=cache.get(id);if(existing)return existing;
  const inFlight=pending.get(id);if(inFlight)return inFlight;
  const p=(async()=>{const response=await fetch(RECORD_SHOP_SOURCES[id]);if(!response.ok)throw Error('Audio unavailable');const buffer=await c.decodeAudioData(await response.arrayBuffer());if(c===ctx)cache.set(id,buffer);return buffer;})();
  pending.set(id,p);try{return await p;}finally{if(pending.get(id)===p)pending.delete(id);}
 }
 async function enable(){const token=++serial;try{const c=ctx??new AudioContext();ctx=c;await c.resume();const audio=await load(c,'room');if(token!==serial||c!==ctx||c.state!=='running')return false;master=c.createGain();master.gain.value=.68;master.connect(c.destination);
 const b=c.createBufferSource(),g=c.createGain();b.buffer=audio;b.loop=true;g.gain.value=0;g.gain.linearRampToValueAtTime(.55,c.currentTime+.22);b.connect(g).connect(master);b.start();bed=b;void Promise.allSettled((['sleeve','sleeve2','candy','page','paper'] as SoundId[]).map(id=>load(c,id)));return true;}catch{if(token===serial)close();return false}}
 async function play(id:ThemeDef['id']){const key=cues[id],c=ctx,m=master;if(!key||!c||!m||c.state!=='running')return;const t=c.currentTime;if(t-last<.30)return;last=t;try{const b=await load(c,key);if(c!==ctx||m!==master||last!==t||c.currentTime-t>.22)return;if(voice&&voiceGain){const now=c.currentTime;try{voiceGain.gain.setValueAtTime(voiceGain.gain.value,now);voiceGain.gain.linearRampToValueAtTime(0,now+.03);voice.stop(now+.035);}catch{/* ended */}}
 const s=c.createBufferSource(),g=c.createGain();s.buffer=b;g.gain.value=.72;s.connect(g).connect(m);s.start();voice=s;voiceGain=g;s.onended=()=>{s.disconnect();g.disconnect();if(voice===s){voice=null;voiceGain=null}};}catch{/* material cue is optional */}}
 function close(){serial++;const c=ctx;ctx=null;if(master&&c){master.gain.cancelScheduledValues(c.currentTime);master.gain.setValueAtTime(0,c.currentTime);master.disconnect();}try{voice?.stop();}catch{}try{bed?.stop();}catch{}voice=null;voiceGain=null;bed=null;master=null;cache.clear();pending.clear();last=-Infinity;if(c&&c.state!=='closed')void c.close().catch(()=>{});}
 return {enable,play,close};
}
