// Original photo-print cutout miniature paper theatres for the first-run edition gallery. One-shot CSS animation,
// no canvas or layout shifts. Original Foley is owned separately by the first-start screen. Each motif is theme-related.
import { For, Match, Switch } from 'solid-js';
import type { ThemeDef } from './theme';
import { prefs } from '../state/prefs';
import { EDITION_COLORS } from './editionCopy';
import blackDisc from '../assets/edition-reveal/black-disc.png';
import blackSleeve from '../assets/edition-reveal/black-sleeve.png';
import whiteDisc from '../assets/edition-reveal/white-disc.png';
import whiteSleeve from '../assets/edition-reveal/white-sleeve.png';
import burntFlyer from '../assets/edition-reveal/burnt-flyer.png';
import match from '../assets/edition-reveal/match.png';
import moon from '../assets/edition-reveal/moon.png';
import city from '../assets/edition-reveal/city.png';
import limeLeft from '../assets/edition-reveal/lime-left.png';
import limeRight from '../assets/edition-reveal/lime-right.png';
import blueprint from '../assets/edition-reveal/blueprint.png';
import cable from '../assets/edition-reveal/cable.png';
import cherries from '../assets/edition-reveal/cherries.png';
import cherryDisc from '../assets/edition-reveal/cherry-disc.png';
import wrapperLeft from '../assets/edition-reveal/wrapper-left.png';
import wrapperRight from '../assets/edition-reveal/wrapper-right.png';
import candyCenter from '../assets/edition-reveal/candy-center.png';
import lollipop from '../assets/edition-reveal/lollipop.png';
import newspaper from '../assets/edition-reveal/newspaper.png';
import goldDisc from '../assets/edition-reveal/gold-disc.png';


type Id = ThemeDef['id'];
export const EDITION_COVER_IMAGE:Record<Id,string>={dark:blackSleeve,light:whiteSleeve,burnt:burntFlyer,candy:candyCenter,press:newspaper,afterdark:moon,lime:limeLeft,cobalt:blueprint,cherry:cherryDisc,gold:goldDisc};
const FLIES: Record<Id, number>={dark:7,light:6,burnt:10,candy:11,press:8,afterdark:7,lime:10,cobalt:8,cherry:8,gold:14};
const scatter=(id:Id)=>Array.from({length:FLIES[id]},(_,i)=>{
  const count=FLIES[id], a=(i/count)*Math.PI*2+(i%3-1)*.14, d=(id==='gold'?48:34)+(i*37%100);
  return{x:Math.cos(a)*d,y:Math.sin(a)*(18+i*13%35),r:(i*73%110)-55,wait:100+i*29%200,scale:.65+(i%5)*.13};
});

function CutPapers(p:{id:Id}) {
  return <For each={scatter(p.id)}>{v=><g class="reveal-fly" style={{
    '--fly-x':v.x+'px','--fly-y':v.y+'px','--fly-r':v.r+'deg','--fly-delay':v.wait+'ms','--fly-scale':String(v.scale)
  }}>
    <Switch>
      <Match when={p.id==='candy'}><path class="reveal-accent" d="M-9 -6 -3 -3 -1 -9 3 -4 9 -7 7 6 -7 7Z"/><path class="reveal-paper" d="M-3 -4H3V5H-3Z"/></Match>
      <Match when={p.id==='gold'}><path class="reveal-accent" d="M0 -10 2 -3 9 0 2 2 0 10 -2 3 -9 0 -2 -2Z"/><path class="reveal-paper" d="M0 -5 1 -1 5 0 1 1 0 5 -1 1 -5 0 -1 -1Z"/></Match>
      <Match when={p.id==='burnt'}><path class="reveal-accent" d="M-5 5 -2 -8 2 -1 6 -5 5 5Z"/><path class="reveal-paper" d="M0 2 1 -5 3 2Z"/></Match>
      <Match when={p.id==='lime'}><path class="reveal-accent" d="M0 -9 Q7 1 4 5Q0 9 -4 5Q-7 1 0 -9Z"/><circle class="reveal-paper" cx="-1" cy="1" r="1.3"/></Match>
      <Match when={p.id==='cobalt'}><path class="reveal-sheet" d="M-6 -6H6V6H-6Z"/><path class="reveal-ink-line" d="M-4 0H4M0 -4V4" stroke-width="1.1" fill="none"/></Match>
      <Match when={p.id==='cherry'}><circle class="reveal-accent" cx="-3" cy="2" r="4"/><circle class="reveal-accent" cx="4" cy="4" r="4"/><path class="reveal-paper-line" d="M-3 -2Q0 -7 2 -7Q5 -4 4 0" fill="none" stroke-width="1.3"/></Match>
      <Match when={p.id==='afterdark'}><path class="reveal-paper" d="M0 -7 1.7 -1.8 7 0 1.7 1.8 0 7 -1.7 1.8 -7 0 -1.7 -1.8Z"/></Match>
      <Match when={p.id==='dark'}><path class="reveal-paper-line" d="M-7 2Q-3 -5 6 -6M-4 4Q0 -2 7 -3" stroke-width="2" fill="none"/></Match>
      <Match when={p.id==='light'||p.id==='press'}><path class="reveal-paper" d="M-8 -4 7 -6 9 4 -7 6Z"/><path class="reveal-ink-line" d="M-4 -1 4 -2M-5 2 2 1" stroke-width="1" fill="none"/></Match>
    </Switch>
  </g>}</For>;
}

export function EditionReveal(p:{th:ThemeDef;active:boolean;cover?:boolean}) {
  const ink=()=>p.th.cut?.ink??(p.th.light?p.th.t.fg:p.th.t.bg1);
  const paper=()=>p.th.css['--paper']??(p.th.light?p.th.t.bg1:p.th.t.fg);
  const color=()=>p.th.cut?.fill??p.th.css['--logo-low'];
  return <div class="edition-reveal" data-reveal-edition={p.th.id} data-reveal-active={p.active&&prefs().liveSky?'true':'false'} aria-hidden="true" style={{
    '--rev-ink':ink(),'--rev-paper':paper(),'--rev-accent':color(),
    '--rev-sheet':p.th.css['--sheet']??p.th.t.bg6,'--rev-second':p.th.css['--second']??p.th.t.blue,
    '--rev-swatch-base':p.th.t.bg1,'--rev-swatch-second':p.th.css['--second']??p.th.t.fg,
  }}>
    <svg class="edition-reveal-art" viewBox={p.cover?"54 -12 248 132":"0 0 340 105"} role="presentation">
      <Switch><Match when={!p.cover}><g class="reveal-fly-origin" transform="translate(170 51)"><CutPapers id={p.th.id}/></g></Match></Switch>
      <Switch>
        <Match when={p.th.id==='candy'}>
          <g class="reveal-wrapper-left"><image href={wrapperLeft} x="70" y="29" width="104" height="63"/></g>
          <g class="reveal-wrapper-right"><image href={wrapperRight} x="185" y="24" width="101" height="70"/></g>
          <g class="reveal-candy"><image href={candyCenter} x="129" y="25" width="79" height="77"/></g>
          <g class="reveal-wrapper-seal"><image href={candyCenter} x="129" y="25" width="79" height="77"/></g>
          <g class="reveal-lollipop"><image href={lollipop} x="145" y="-1" width="102" height="106"/></g>
        </Match>
        <Match when={p.th.id==='gold'}>
          <g class="reveal-gold-disc"><image href={goldDisc} x="119" y="0" width="104" height="104"/></g>
          <defs><clipPath id="reveal-gold-disc-clip"><circle cx="171" cy="52" r="49"/></clipPath></defs>
          <Switch><Match when={!p.cover}><g clip-path="url(#reveal-gold-disc-clip)"><path class="reveal-metal-glint reveal-paper" d="M109 10 119 8 191 88 181 93Z"/></g></Match></Switch>
        </Match>
        <Match when={p.th.id==='dark'}>
          <g class="reveal-vinyl"><image href={blackDisc} x="154" y="5" width="97" height="97"/></g>
          <g class="reveal-black-sleeve"><image href={blackSleeve} x="94" y="7" width="99" height="99" transform="rotate(-5 144 56)"/></g>
        </Match>
        <Match when={p.th.id==='light'}>
          <g class="reveal-white-record"><image href={whiteDisc} x="152" y="4" width="96" height="96"/></g>
          <g class="reveal-white-peel"><image href={whiteSleeve} x="91" y="12" width="94" height="94" transform="rotate(-9 138 59)"/></g>
        </Match>
        <Match when={p.th.id==='burnt'}>
          <g class="reveal-burnt-cover"><image href={burntFlyer} x="104" y="-1" width="103" height="106" transform="rotate(-5 155 52)"/></g>
          <g class="reveal-match"><image href={match} x="167" y="5" width="94" height="103"/></g>
        </Match>
        <Match when={p.th.id==='afterdark'}>
          <g class="reveal-moon"><image href={moon} x="134" y="-3" width="86" height="86"/></g>
          <g class="reveal-night-city"><image href={city} x="94" y="12" width="160" height="94" preserveAspectRatio="xMidYMax meet"/></g>
        </Match>
        <Match when={p.th.id==='lime'}>
          <g class="reveal-lime-left"><image href={limeLeft} x="88" y="5" width="85" height="95" transform="rotate(-7 131 53)"/></g>
          <g class="reveal-lime-right"><image href={limeRight} x="174" y="3" width="85" height="95" transform="rotate(9 216 51)"/></g>
        </Match>
        <Match when={p.th.id==='cobalt'}>
          <g class="reveal-blueprint"><image href={blueprint} x="83" y="3" width="126" height="103" transform="rotate(-5 146 55)"/></g>
          <g class="reveal-cable"><image href={cable} x="173" y="6" width="95" height="96" transform="rotate(10 221 54)"/></g>
        </Match>
        <Match when={p.th.id==='cherry'}>
          <g class="reveal-cherry-vinyl"><image href={cherryDisc} x="105" y="4" width="95" height="95"/></g>
          <g class="reveal-cherry-pair"><image href={cherries} x="163" y="-2" width="104" height="106"/></g>
        </Match>
        <Match when={p.th.id==='press'}>
          <g class="reveal-paper-back"><svg x="100" y="10" width="63" height="94" viewBox="133 0 133 260" {...{transform:"rotate(-12 132 57)"}}><image href={newspaper} x="0" y="0" width="266" height="260"/></svg></g>
          <g class="reveal-paper-front"><g transform="rotate(7 206 50)"><image href={newspaper} x="153" y="-2" width="106" height="104"/></g></g>
        </Match>
      </Switch>
    </svg>
    <Switch><Match when={!p.cover}><div class="edition-reveal-line"><b>{EDITION_COLORS[p.th.id].title}</b><small>{EDITION_COLORS[p.th.id].detail}</small><span class="edition-swatches" aria-hidden="true"><i/><i/><i/></span></div></Match></Switch>
  </div>;
}
