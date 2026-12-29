// Independent, stationary optical-fibre style points. No canvas, timers or frame loop.
// The short trails illuminate discrete points in succession; each has its own geometry and cadence.
import { For } from 'solid-js';
import { prefs } from '../state/prefs';

function random(seed: number) {
  let n=seed;
  return () => { n=(n*1664525+1013904223)>>>0; return n/4294967296; };
}
const rnd=random(80314);
const stars=Array.from({length:208},()=>({
  x:3+rnd()*94, y:rnd()<.49?rnd()*20:80+rnd()*20, size:1+rnd()**2*3.1,
  phase:-rnd()*16, period:3.6+rnd()*10.6, level:.25+rnd()**1.6*.68,
  tint:rnd()<.09?'var(--accent)':'var(--fg-hi)',
}));

// All route coordinates are normalized into the responsive backdrop. Points are irregularly spaced;
// durations and start phases are incommensurate: no synchronized sweeping lines.
const routes=[
  {x:4,y:6,dx:14,dy:4,bend:-.7,count:29,cycle:9.7,phase:-9,travel:.63,level:.94},
  {x:88,y:10,dx:-15,dy:-6,bend:.8,count:25,cycle:13.1,phase:-11.2,travel:.82,level:.86},
  {x:7,y:90,dx:19,dy:4,bend:1.2,count:37,cycle:15.7,phase:-12.4,travel:1.03,level:.98},
  {x:95,y:92,dx:-14,dy:-5,bend:-.8,count:26,cycle:11.3,phase:-6.7,travel:.75,level:.91},
  {x:2,y:50,dx:3,dy:-16,bend:.6,count:21,cycle:17.9,phase:-11.6,travel:.57,level:.8},
  {x:72,y:96,dx:10,dy:-6,bend:.4,count:14,cycle:20.3,phase:-12.2,travel:.42,level:.9},
  {x:97,y:35,dx:-3,dy:-17,bend:-.5,count:23,cycle:23.7,phase:-13.1,travel:.9,level:.84},
] as const;

export function OpeningStarlight() {
  return <div class="opening-starlight" data-starlight-motion={prefs().liveSky?'on':'off'} aria-hidden="true">
    <For each={stars}>{s=><i class={["fibre-star",{"fibre-bright":s.size>2.45}]} style={{left:s.x+'%',top:s.y+'%',width:s.size+'px',height:s.size+'px','--fibre-level':String(s.level),'--fibre-ink':s.tint,'animation-duration':s.period+'s','animation-delay':s.phase+'s'}}/>}</For>
    <For each={routes}>{r=><div class="shoot-route" data-route-angle={Math.atan2(r.dy,r.dx).toFixed(4)} data-route-length={Math.hypot(r.dx,r.dy).toFixed(4)} data-route-cycle={r.cycle} data-route-travel={r.travel}>
      <For each={Array.from({length:r.count},(_,i)=>i)}>{i=>{
        const f=i/(r.count-1), offset=(i%3-1)*.065, size=2.1+(i%4)*.5;
        return <i class="fibre-shoot" style={{left:(r.x+r.dx*f+offset)+'%',top:(r.y+r.dy*f+r.bend*Math.sin(Math.PI*f))+'%',width:size+'px',height:size+'px','--fibre-level':String(Math.min(1,r.level*(.98+(i%4)*.04))),'animation-duration':r.cycle+'s','animation-delay':(r.phase+r.travel*f)+'s'}}/>;
      }}</For>
    </div>}</For>
  </div>;
}
