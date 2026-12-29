// Independent, stationary optical-fibre style points. No canvas, timers or frame loop.
// The short trails illuminate discrete points in succession; each has its own geometry and cadence.
import { For } from 'solid-js';
import { prefs } from '../state/prefs';

function random(seed: number) {
  let n=seed;
  return () => { n=(n*1664525+1013904223)>>>0; return n/4294967296; };
}
const rnd=random(80314);
const stars=Array.from({length:244},()=>({
  x:rnd()*100, y:rnd()*100, size:0.8+rnd()**2*2.1,
  phase:-rnd()*16, period:3.6+rnd()*10.6, level:.17+rnd()**2*.62,
  tint:rnd()<.09?'var(--accent)':'var(--fg-hi)',
}));

// All route coordinates are normalized into the responsive backdrop. Points are irregularly spaced;
// durations and start phases are incommensurate: no synchronized sweeping lines.
const routes=[
  {x:6,y:8,dx:17,dy:-6,bend:1.1,count:29,cycle:9.7,phase:-9.0,travel:.6,level:.83},
  {x:81,y:4,dx:-12,dy:7,bend:-.9,count:23,cycle:13.1,phase:-11.3,travel:.82,level:.7},
  {x:8,y:83,dx:23,dy:9,bend:1.7,count:37,cycle:15.7,phase:-12.6,travel:1.03,level:.95},
  {x:94,y:80,dx:-14,dy:14,bend:-1.2,count:26,cycle:11.3,phase:-6.8,travel:.72,level:.83},
  {x:3,y:44,dx:5,dy:-20,bend:.6,count:21,cycle:17.9,phase:-11.9,travel:.57,level:.65},
  {x:70,y:93,dx:10,dy:-7,bend:.4,count:14,cycle:20.3,phase:-12.5,travel:.42,level:.81},
  {x:88,y:25,dx:6,dy:-15,bend:-.5,count:25,cycle:23.7,phase:-13.3,travel:.9,level:.8},
] as const;

export function OpeningStarlight() {
  return <div class="opening-starlight" data-starlight-motion={prefs().liveSky?'on':'off'} aria-hidden="true">
    <For each={stars}>{s=><i class="fibre-star" style={{left:s.x+'%',top:s.y+'%',width:s.size+'px',height:s.size+'px','--fibre-level':String(s.level),'--fibre-ink':s.tint,'animation-duration':s.period+'s','animation-delay':s.phase+'s'}}/>}</For>
    <For each={routes}>{r=><div class="shoot-route" data-route-angle={Math.atan2(r.dy,r.dx).toFixed(4)} data-route-length={Math.hypot(r.dx,r.dy).toFixed(4)} data-route-cycle={r.cycle} data-route-travel={r.travel}>
      <For each={Array.from({length:r.count},(_,i)=>i)}>{i=>{
        const f=i/(r.count-1), offset=(i%3-1)*.065, size=1.65+(i%4)*.45;
        return <i class="fibre-shoot" style={{left:(r.x+r.dx*f+offset)+'%',top:(r.y+r.dy*f+r.bend*Math.sin(Math.PI*f))+'%',width:size+'px',height:size+'px','--fibre-level':String(Math.min(1,r.level*(.96+(i%4)*.06))),'animation-duration':r.cycle+'s','animation-delay':(r.phase+r.travel*f)+'s'}}/>;
      }}</For>
    </div>}</For>
  </div>;
}
