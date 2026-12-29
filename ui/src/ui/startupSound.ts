import startup from '../assets/record-shop-audio/stin-startup-scratch.wav';
// A short original sonic signature; never send it through the DAW engine.
// One attempt per UI session; if a browser blocks autoplay, remain silent.
let played=false;
let active:HTMLAudioElement|null=null;
export function stopStartupSound(){const a=active;active=null;if(a)try{a.pause();}catch{/* device closed */}}
export function playStartupSound(enabled:boolean):void {
 if(!enabled||played)return;
 played=true;
 try{
   const sound=new Audio(startup);active=sound;
   sound.addEventListener("ended",()=>{if(active===sound)active=null;},{once:true});
   sound.volume=.83;
   sound.preload='auto';
   void sound.play().catch(()=>{if(active===sound)active=null;/* Autoplay blocked; never retry on a later gesture. */});
 }catch{/* Audio device unavailable; launch must continue. */}
}
