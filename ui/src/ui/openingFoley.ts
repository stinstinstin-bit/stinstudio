// Original non-musical material Foley for the first-run record-store gallery.
// All samples are deterministic and generated locally; no external recordings or DAW engine.
import type { ThemeDef } from './theme';
export const FOLEY_RATE = 24000;
export const OPENING_MASTER_GAIN=.78, OPENING_ROOM_GAIN=.70, OPENING_CUE_GAIN=.84;
export type OpeningCue = ThemeDef['id'] | 'room';
type Layer = { at:number; length:number; gain:number; low:number; high:number; attack:number; decay:number; texture:number; pan:number };
const layer=(at:number,length:number,gain:number,low:number,high:number,attack=.018,decay=.08,texture=.0,pan=0):Layer=>({at,length,gain,low,high,attack,decay,texture,pan});
const cues:Record<ThemeDef['id'],Layer[]>={
  // Sleeves slide, record slips free, needle rests. No musical material.
  dark:[layer(.035,.40,.25,220,3200,.055,.11,.18,-.2),layer(.27,.31,.12,100,1300,.025,.13,.4,.24),layer(.54,.055,.26,400,4500,.002,.045,.15,.1)],
  light:[layer(.035,.30,.15,500,5400,.025,.08,.6,-.24),layer(.19,.26,.20,420,4400,.015,.09,.8,.21),layer(.46,.09,.15,110,1600,.005,.075,.2)],
  burnt:[layer(.035,.18,.20,130,2400,.012,.12,.35),layer(.20,.16,.3,650,6500,.007,.055,.6,.15),layer(.34,.32,.11,900,5400,.035,.20,.8,-.1)],
  afterdark:[layer(.04,.79,.26,40,540,.26,.24,.05,-.15),layer(.35,.44,.14,240,1900,.10,.17,.15,.2)],
  lime:[layer(.06,.15,.24,220,3200,.01,.07,.65,-.24),layer(.22,.18,.24,300,4200,.012,.12,.72,.24),layer(.39,.33,.105,620,6500,.035,.22,.85)],
  cobalt:[layer(.04,.48,.16,250,3400,.065,.06,.37,-.16),layer(.35,.13,.14,210,1600,.012,.09,.17,.26),layer(.60,.053,.30,140,4900,.001,.048,.2,.1)],
  cherry:[layer(.06,.35,.13,140,2500,.05,.12,.24,-.15),layer(.34,.14,.24,100,1800,.004,.105,.2,.23),layer(.46,.12,.17,160,2600,.003,.085,.25,-.14)],
  candy:[layer(.025,.21,.18,750,7200,.025,.04,.85,-.25),layer(.18,.28,.29,480,7200,.015,.10,.92,.3),layer(.37,.18,.15,700,6200,.012,.08,.8,-.18),layer(.57,.085,.24,180,3400,.002,.07,.25)],
  press:[layer(.03,.27,.24,160,3600,.018,.08,.55,-.24),layer(.24,.34,.25,240,4300,.038,.11,.58,.25),layer(.51,.26,.20,400,5100,.027,.075,.79,-.08),layer(.71,.13,.11,100,2200,.005,.09,.18)],
  gold:[layer(.05,.32,.18,290,4200,.05,.10,.24,-.2),layer(.29,.15,.18,600,5700,.006,.12,.35,.2)]
};
const rand=(seed:number)=>()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/4294967296*2-1};
const smooth=(x:number)=>{x=Math.max(0,Math.min(1,x));return x*x*(3-2*x)};
const envelope=(t:number,l:Layer)=>smooth(t/l.attack)*smooth((l.length-t)/l.decay);
export function renderOpeningCue(id:OpeningCue):[Float32Array<ArrayBuffer>,Float32Array<ArrayBuffer>] {
  const rate=FOLEY_RATE, n=Math.round(rate*(id==='room'?12:1.12));
  const left=new Float32Array(n), right=new Float32Array(n);
  const r=rand(5712+Array.from(id).reduce((s,c)=>s*31+c.charCodeAt(0),0));
  if(id==='room'){
    // Circular room tone, distant street/ventilation and dry groove crackle. No beat or melody.
    let a=0,b=0,c=0,d=0,airL=0,airR=0;
    for(let i=0;i<n;i++){
      const time=i/rate;const w=r(),v=r();
      a+=.025*(w-a);b+=.007*(a-b);c+=.024*(v-c);d+=.007*(c-d);airL+=.19*(w-airL);airR+=.19*(v-airR);
      const crack=(r()>.9987?r()*.065:0);
      const drift=.84+.12*Math.sin(time*Math.PI/6)+.04*Math.cos(time*Math.PI/2);
      const edge=smooth(Math.min(i,n-1-i)/(rate*.10));
      left[i]=(a*.18+b*.32+airL*.07+crack)*drift*edge;
      right[i]=(c*.18+d*.32+airR*.07+crack*.72)*drift*edge;
    }
  }else{
    for(const l of cues[id]){
      const start=Math.round(l.at*rate), length=Math.round(l.length*rate);
      const alpha=1-Math.exp(-2*Math.PI*l.high/rate), beta=1-Math.exp(-2*Math.PI*l.low/rate);
      let lp=0,hp=0,burst=0;
      for(let j=0;j<length&&start+j<n;j++){
        const t=j/rate,w=r();lp+=alpha*(w-lp);hp+=beta*(lp-hp);
        if(r()>1-l.texture*.085)burst=.35+Math.abs(r())*.65;
        burst*=.91;
        const s=(lp-hp)*l.gain*envelope(t,l)*(1+burst*1.7);
        left[start+j]+=s*Math.sqrt((1-l.pan)/2);right[start+j]+=s*Math.sqrt((1+l.pan)/2);
      }
    }
    // Inharmonic metallic foil ping and contact clicks, not a pitched musical phrase.
    const resonant=id==='gold'?{at:.37,gain:.13,decay:.14,f:[1137,1873,2921,4643]}:id==='cobalt'?{at:.61,gain:.064,decay:.043,f:[478,1168,2183]}:id==='dark'?{at:.54,gain:.03,decay:.04,f:[220,650,1703]}:null;
    if(resonant)for(let j=0;j<n-Math.round(resonant.at*rate);j++){
      const t=j/rate,g=resonant.gain*smooth(t/.003)*Math.exp(-t/resonant.decay);
      const s=resonant.f.reduce((a,f,k)=>a+Math.sin(2*Math.PI*f*t)*Math.exp(-t*k*6)/(k+1),0)*g;
      const i=j+Math.round(resonant.at*rate);left[i]+=s*.75;right[i]+=s*.60;
    }
  }
  // Guarantee clean boundaries and a modest peak independent of material layer density.
  const max=id==='room'?.095:.36;
  let peak=0;for(let i=0;i<n;i++)peak=Math.max(peak,Math.abs(left[i]),Math.abs(right[i]));
  const g=Math.min(1,max/Math.max(peak,1e-8));
  for(let i=0;i<n;i++){const fade=smooth(Math.min(i,n-1-i)/(rate*.004))*g;left[i]*=fade;right[i]*=fade;}
  return [left,right];
}

/** One opt-in, screen-scoped context; only one material cue can sound at once.
 * Close synchronously silences it before the project can open. */
export function createOpeningAudio() {
  let ctx:AudioContext|null=null, master:GainNode|null=null, room:AudioBufferSourceNode|null=null;
  let cue:{source:AudioBufferSourceNode;gain:GainNode}|null=null;
  let generation=0,lastAt=-Infinity,lastId:OpeningCue|null=null;
  const cache=new Map<OpeningCue,AudioBuffer>();
  function buffer(c:AudioContext,id:OpeningCue){
    const old=cache.get(id);if(old)return old;
    const [l,r]=renderOpeningCue(id);
    const b=c.createBuffer(2,l.length,FOLEY_RATE);
    b.copyToChannel(l,0);b.copyToChannel(r,1);cache.set(id,b);return b;
  }
  async function enable(){
    if(ctx?.state==='running'&&master)return true;
    const token=++generation;
    try{
      const c=ctx??new AudioContext();ctx=c;
      await c.resume();
      if(token!==generation||c!==ctx||c.state!=='running')return false;
      master=c.createGain();master.gain.value=OPENING_MASTER_GAIN;master.connect(c.destination);
      const bed=c.createBufferSource(),g=c.createGain();
      bed.buffer=buffer(c,'room');bed.loop=true;g.gain.setValueAtTime(0,c.currentTime);g.gain.linearRampToValueAtTime(OPENING_ROOM_GAIN,c.currentTime+.36);
      bed.connect(g).connect(master);bed.start();room=bed;return true;
    }catch{if(token===generation)close();return false;}
  }
  function play(id:ThemeDef['id']){
    const c=ctx,m=master;if(!c||!m||c.state!=='running')return;
    const t=c.currentTime;
    if(t-lastAt<.12 || (id===lastId&&t-lastAt<.7))return;
    if(cue){const {source,gain}=cue;try{gain.gain.cancelScheduledValues(t);gain.gain.setValueAtTime(gain.gain.value,t);gain.gain.linearRampToValueAtTime(0,t+.035);source.stop(t+.038);}catch{/* ended */}}
    const source=c.createBufferSource(),gain=c.createGain();
    source.buffer=buffer(c,id);gain.gain.value=OPENING_CUE_GAIN;source.connect(gain).connect(m);source.start();
    cue={source,gain};source.onended=()=>{source.disconnect();gain.disconnect();if(cue?.source===source)cue=null;};
    lastAt=t;lastId=id;
  }
  function close(){
    generation++;const c=ctx;ctx=null;
    if(master&&c){master.gain.cancelScheduledValues(c.currentTime);master.gain.setValueAtTime(0,c.currentTime);master.disconnect();}
    try{room?.stop();}catch{/* ended */}try{cue?.source.stop();}catch{/* ended */}
    room=null;cue=null;master=null;lastAt=-Infinity;lastId=null;cache.clear();
    if(c&&c.state!=='closed')void c.close().catch(()=>{});
  }
  return {enable,play,close};
}
