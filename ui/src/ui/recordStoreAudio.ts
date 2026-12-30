// Quiet, edition-specific physical material cues. All are derived from
// the attributed field recordings; no music or voice is mixed into the DAW.
import type { ThemeDef } from './theme';
import dark from '../assets/record-shop-audio/v3/dark.wav';
import light from '../assets/record-shop-audio/v3/light.wav';
import burnt from '../assets/record-shop-audio/v3/burnt.wav';
import candy from '../assets/record-shop-audio/v3/candy.wav';
import press from '../assets/record-shop-audio/v3/press.wav';
import afterdark from '../assets/record-shop-audio/v3/afterdark.wav';
import lime from '../assets/record-shop-audio/v3/lime.wav';
import cobalt from '../assets/record-shop-audio/v3/cobalt.wav';
import cherry from '../assets/record-shop-audio/v3/cherry.wav';
import gold from '../assets/record-shop-audio/v3/gold.wav';
export const RECORD_SHOP_SOURCES={dark,light,burnt,candy,press,afterdark,lime,cobalt,cherry,gold} as const;
type SoundId=keyof typeof RECORD_SHOP_SOURCES;
export const ROOM_AUDIO={master:1,cue:1,dwellMs:120,minGapSeconds:.24} as const;
export const RECORD_SHOP_CREDIT='Edition-specific recorded Foley. No continuous room noise or music. See audio credits for sources and licenses.';
export function createRecordStoreAudio(){
 let ctx:AudioContext|null=null,master:GainNode|null=null,voice:AudioBufferSourceNode|null=null,voiceGain:GainNode|null=null,serial=0,last=-Infinity,cueSerial=0;
 let hoverTimer:ReturnType<typeof setTimeout>|null=null;
 const cache=new Map<SoundId,AudioBuffer>(),pending=new Map<SoundId,Promise<AudioBuffer>>();
 async function load(c:AudioContext,id:SoundId){
  const existing=cache.get(id);if(existing)return existing;
  const inFlight=pending.get(id);if(inFlight)return inFlight;
  const p=(async()=>{const response=await fetch(RECORD_SHOP_SOURCES[id]);if(!response.ok)throw Error('Audio unavailable');const buffer=await c.decodeAudioData(await response.arrayBuffer());if(c===ctx)cache.set(id,buffer);return buffer;})();
  pending.set(id,p);try{return await p;}finally{if(pending.get(id)===p)pending.delete(id);}
 }
 async function enable(gesture=true){
  if(ctx&&master&&ctx.state==='running')return true;
  const token=++serial;
  try{
   const c=ctx??new AudioContext();ctx=c;
   // A suspended context may be blocked by the browser's autoplay policy. Do not wait
   // on a resume promise at startup; retry from an actual user activation instead.
   if(c.state!=='running'){
    if(!gesture)return false;
    let timer:ReturnType<typeof setTimeout>|undefined;
    try{await Promise.race([c.resume(),new Promise<void>(done=>{timer=setTimeout(done,1000);})]);}
    finally{if(timer!==undefined)clearTimeout(timer);}
   }else await Promise.resolve(); // keep the startup cancellable before creating a gain
   if(token!==serial||c!==ctx||c.state!=='running')return false;
   master=c.createGain();master.gain.value=ROOM_AUDIO.master;master.connect(c.destination);
   void Promise.allSettled((Object.keys(RECORD_SHOP_SOURCES) as SoundId[]).map(id=>load(c,id)));return true;
  }catch{if(token===serial)close();return false;}
 }
 function cancelPending(){cueSerial++;if(hoverTimer!==null){clearTimeout(hoverTimer);hoverTimer=null;}}
 // Intentional hover only: a fast sweep over the grid stays quiet. A newer
 // hover cancels the old request even while a tiny cue is decoding.
 function play(id:ThemeDef['id']){
  cancelPending();const c=ctx,m=master,token=cueSerial;
  if(!c||!m||c.state!=='running')return;
  hoverTimer=setTimeout(()=>{hoverTimer=null;void cue(id,c,m,token);},ROOM_AUDIO.dwellMs);
 }
 async function cue(id:ThemeDef['id'],c:AudioContext,m:GainNode,token:number){
  if(c!==ctx||m!==master||token!==cueSerial||c.state!=='running'||c.currentTime-last<ROOM_AUDIO.minGapSeconds)return;
  try{
   const b=await load(c,id);if(c!==ctx||m!==master||token!==cueSerial||c.state!=='running')return;
   const now=c.currentTime;if(now-last<ROOM_AUDIO.minGapSeconds)return;last=now;
   if(voice&&voiceGain){try{voiceGain.gain.cancelScheduledValues(now);voiceGain.gain.setValueAtTime(voiceGain.gain.value,now);voiceGain.gain.linearRampToValueAtTime(0,now+.025);voice.stop(now+.03);}catch{/* ended */}}
   const s=c.createBufferSource(),g=c.createGain();s.buffer=b;g.gain.value=ROOM_AUDIO.cue;s.connect(g).connect(m);s.start();voice=s;voiceGain=g;
   s.onended=()=>{s.disconnect();g.disconnect();if(voice===s){voice=null;voiceGain=null;}};
  }catch{/* audio is optional */}
 }
 function close(){
  serial++;cancelPending();const c=ctx;ctx=null;
  if(master&&c){master.gain.cancelScheduledValues(c.currentTime);master.gain.setValueAtTime(0,c.currentTime);master.disconnect();}
  try{voice?.stop();}catch{}voice=null;voiceGain=null;master=null;cache.clear();pending.clear();last=-Infinity;
  if(c&&c.state!=='closed')void c.close().catch(()=>{});
 }
 return {enable,play,cancelPending,close};
}
