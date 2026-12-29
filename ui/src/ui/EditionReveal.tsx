// Original miniature paper theatres for the first-run edition gallery. One-shot CSS animation,
// no canvas, audio, layout shifts, or shared generic confetti. Each motif and particle is theme-related.
import { For, Match, Switch } from 'solid-js';
import type { ThemeDef } from './theme';
import { prefs } from '../state/prefs';

type Id = ThemeDef['id'];
const LINES: Record<Id,string> = {
  dark:'from the crates', light:'fresh out the sleeve', burnt:'let it cook',
  candy:'sweet on the bounce', press:'keep the swing', afterdark:'one more take',
  lime:'extra zest', cobalt:'built from scratch', cherry:'side a / repeat', gold:'the master cut',
};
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

export function EditionReveal(p:{th:ThemeDef;active:boolean}) {
  const ink=()=>p.th.cut?.ink??(p.th.light?p.th.t.fg:p.th.t.bg1);
  const paper=()=>p.th.css['--paper']??(p.th.light?p.th.t.bg1:p.th.t.fg);
  const color=()=>p.th.cut?.fill??p.th.css['--logo-low'];
  return <div class="edition-reveal" data-reveal-edition={p.th.id} data-reveal-active={p.active&&prefs().liveSky?'true':'false'} aria-hidden="true" style={{
    '--rev-ink':ink(),'--rev-paper':paper(),'--rev-accent':color(),
    '--rev-sheet':p.th.css['--sheet']??p.th.t.bg6,'--rev-second':p.th.css['--second']??p.th.t.blue,
  }}>
    <svg class="edition-reveal-art" viewBox="0 0 340 105" role="presentation">
      <g class="reveal-fly-origin" transform="translate(170 51)"><CutPapers id={p.th.id}/></g>
      <Switch>
        <Match when={p.th.id==='candy'}>
          <g class="reveal-wrapper-left"><path class="reveal-ink" d="M96 25 113 34 139 33 141 75 112 72 92 81 101 59 91 48Z"/><path class="reveal-accent" d="M101 33 116 41 134 39 134 68 112 64 100 74 108 56Z"/><path class="reveal-paper" d="M111 39H119V66H111Z"/></g>
          <g class="reveal-wrapper-right"><path class="reveal-ink" d="M199 34 225 33 243 24 237 46 249 57 240 81 224 72 200 75Z"/><path class="reveal-sheet" d="M205 40 224 40 237 32 232 48 242 59 234 73 224 65 205 69Z"/><path class="reveal-paper" d="M222 40H228V65H222Z"/></g>
          <g class="reveal-candy"><path class="reveal-ink" d="M130 34 159 26 204 36 208 69 181 82 133 73 124 53Z"/><path class="reveal-paper" d="M134 38 159 32 198 40 202 65 177 76 138 68 130 53Z"/><path class="reveal-accent" d="M144 39 159 35 181 39 196 50 190 63 176 72 149 66 138 53Z"/><path class="reveal-paper-line" stroke-width="2.5" fill="none" d="M153 44q-10 9 3 15t19-9q-5-7-11 0"/></g>
          <g class="reveal-wrapper-seal"><path class="reveal-ink" d="M132 31 202 29 207 74 132 77Z"/><path class="reveal-paper" d="M136 36 197 34 201 69 137 73Z"/><path class="reveal-accent" d="M140 41 194 39 196 63 142 66Z"/><text class="reveal-paper reveal-tiny" x="151" y="56">sugar</text></g>
          <g class="reveal-lollipop"><path class="reveal-paper-line" d="M180 51 190 94" stroke-width="5"/><circle class="reveal-ink" cx="175" cy="34" r="24"/><circle class="reveal-paper" cx="175" cy="34" r="20"/><path class="reveal-second-line" d="M175 18c-18 2-18 20 0 24 15 2 20-15 6-19s-18 11-5 14" fill="none" stroke-width="4" stroke-linecap="round"/><circle class="reveal-accent" cx="175" cy="34" r="3"/></g>
        </Match>
        <Match when={p.th.id==='gold'}>
          <g class="reveal-gold-disc"><circle class="reveal-ink" cx="170" cy="50" r="43"/><circle class="reveal-accent" cx="170" cy="50" r="38"/><path class="reveal-paper" d="M170 12A38 38 0 0 1 206 38L170 50 148 18Z"/><g class="reveal-ink-line" stroke-width=".85" fill="none"><circle cx="170" cy="50" r="35"/><circle cx="170" cy="50" r="29"/><circle cx="170" cy="50" r="24"/></g><circle class="reveal-ink" cx="170" cy="50" r="14"/><circle class="reveal-paper" cx="170" cy="50" r="11"/><circle class="reveal-ink" cx="170" cy="50" r="2.6"/></g>
          <defs><clipPath id="reveal-gold-disc-clip"><circle cx="170" cy="50" r="38"/></clipPath></defs><g clip-path="url(#reveal-gold-disc-clip)"><path class="reveal-metal-glint reveal-paper" d="M109 10 119 8 191 88 181 93Z"/></g>
          <g class="reveal-gold-slip"><path class="reveal-ink" d="M104 55 231 44 235 79 108 92Z"/><path class="reveal-paper" d="M109 59 225 50 229 75 114 87Z"/><text class="reveal-ink reveal-stamp" x="123" y="75" rotate="-5">24k</text><path class="reveal-ink-line" d="M176 57 177 78M183 56 184 77M188 56 190 76M199 55 200 76M204 55 205 76M210 54 212 75" stroke-width="2"/></g>
        </Match>
        <Match when={p.th.id==='dark'}>
          <g class="reveal-vinyl"><circle class="reveal-ink" cx="190" cy="50" r="43"/><circle class="reveal-sheet" cx="190" cy="50" r="40"/><g class="reveal-paper-line" fill="none" stroke-width=".9"><circle cx="190" cy="50" r="35"/><circle cx="190" cy="50" r="29"/><circle cx="190" cy="50" r="23"/></g><circle class="reveal-accent" cx="190" cy="50" r="14"/><circle class="reveal-ink" cx="190" cy="50" r="3"/></g><g class="reveal-black-sleeve"><path class="reveal-ink" d="M105 17 166 14 172 90 111 94Z"/><path class="reveal-paper-line" d="M111 24 160 21 165 84 117 87Z" stroke-width="1.6" fill="none"/><path class="reveal-accent" d="M115 34 160 30 163 43 117 48Z"/><path class="reveal-paper-line" d="M119 58 158 55M119 66 148 64" stroke-width="2.2"/></g>
        </Match>
        <Match when={p.th.id==='light'}>
          <g class="reveal-white-record"><circle class="reveal-ink" cx="179" cy="51" r="42"/><circle class="reveal-paper" cx="179" cy="51" r="38"/><circle class="reveal-ink-line" cx="179" cy="51" r="33" fill="none" stroke-width="1"/><circle class="reveal-ink-line" cx="179" cy="51" r="27" fill="none" stroke-width="1"/><circle class="reveal-accent" cx="179" cy="51" r="16"/><circle class="reveal-paper" cx="179" cy="51" r="3"/></g><g class="reveal-white-peel"><path class="reveal-ink" d="M102 26 154 16 166 65 113 77Z"/><path class="reveal-paper" d="M106 29 149 20 160 61 116 71Z"/><path class="reveal-accent" d="M110 36 151 28 154 39 113 47Z"/><path class="reveal-ink-line" d="M116 53 148 46M117 60 142 54" stroke-width="1.4"/></g>
        </Match>
        <Match when={p.th.id==='burnt'}>
          <g class="reveal-burnt-cover"><path class="reveal-ink" d="M114 21 127 24 132 15 145 20 159 14 176 22 191 15 220 21 225 36 218 47 228 67 218 88 202 84 187 93 169 84 151 93 138 82 120 85 118 68 108 58Z"/><path class="reveal-accent" d="M128 28 205 25 213 73 133 79Z"/><path class="reveal-paper" d="M134 33 198 31 203 69 140 73Z"/><text class="reveal-ink reveal-stamp" x="143" y="57" rotate="-2">let it</text><text class="reveal-ink reveal-stamp" x="153" y="72" rotate="-2">cook</text></g><g class="reveal-match"><path class="reveal-paper-line" d="M205 92 188 45" stroke-width="5"/><path class="reveal-accent" d="M188 45q-17-8 2-28-1 11 7 14q7 9-9 14Z"/><path class="reveal-paper" d="M190 42q-6-6 1-11 5 8-1 11Z"/></g>
        </Match>
        <Match when={p.th.id==='afterdark'}>
          <g class="reveal-moon"><circle class="reveal-paper" cx="177" cy="45" r="28"/><path class="reveal-sheet" d="M189 18A28 28 0 1 0 204 64 30 30 0 0 1 189 18Z"/></g><g class="reveal-night-city"><path class="reveal-ink" d="M106 82V52H122V42H139V63H149V32H161V50H173V76H186V51H197V37H211V58H225V73H235V83Z"/><path class="reveal-accent" d="M108 59h6v5h-6zM126 47h5v6h-5zM153 37h4v5h-4zM153 46h4v5h-4zM190 59h5v5h-5zM201 45h5v6h-5zM214 65h5v5h-5z"/></g><g class="reveal-night-ticket"><path class="reveal-accent" d="M111 79 228 76 230 92 110 95Z"/><text class="reveal-ink reveal-tiny" x="138" y="90">02:17 / am</text></g>
        </Match>
        <Match when={p.th.id==='lime'}>
          <g class="reveal-lime-left"><path class="reveal-ink" d="M160 18 A40 40 0 0 0 160 92Z"/><path class="reveal-accent" d="M157 25 A33 33 0 0 0 157 85Z"/><path class="reveal-paper" d="M153 32 A26 26 0 0 0 153 78Z"/><path class="reveal-sheet" d="M151 34 151 53 129 47Q136 36 151 34ZM151 57 135 70 128 55ZM151 61 151 76 139 73Z"/></g><g class="reveal-lime-right"><path class="reveal-ink" d="M172 18A40 40 0 0 1 172 92Z"/><path class="reveal-accent" d="M175 25A33 33 0 0 1 175 85Z"/><path class="reveal-paper" d="M179 32A26 26 0 0 1 179 78Z"/><path class="reveal-sheet" d="M181 34 181 53 203 47Q196 36 181 34ZM181 57 197 70 204 55ZM181 61 181 76 193 73Z"/></g>
        </Match>
        <Match when={p.th.id==='cobalt'}>
          <g class="reveal-blueprint"><path class="reveal-paper" d="M104 19 232 16 233 89 104 92Z"/><path class="reveal-accent" d="M108 23 228 20 229 85 108 88Z"/><g class="reveal-ink-line" stroke-width=".5" opacity=".45"><path d="M120 22V85M133 22V85M146 22V85M159 22V85M172 22V85M185 22V85M198 22V85M211 22V85M109 34H229M109 47H229M109 60H229M109 73H229"/></g><circle class="reveal-ink-line" cx="171" cy="52" r="25" fill="none" stroke-width="1.4"/><circle class="reveal-paper-line" cx="171" cy="52" r="20" fill="none" stroke-width="1.2"/><path class="reveal-ink-line" d="M140 52H202M171 24V80" stroke-width=".8"/></g><g class="reveal-cable"><path class="reveal-paper-line" d="M120 72C129 43 143 92 166 66S196 34 221 65" fill="none" stroke-width="3" stroke-linecap="round"/><path class="reveal-ink" d="M216 61 227 65 224 72 213 68Z"/></g>
        </Match>
        <Match when={p.th.id==='cherry'}>
          <g class="reveal-cherry-vinyl"><circle class="reveal-ink" cx="172" cy="54" r="39"/><circle class="reveal-paper-line" cx="172" cy="54" r="33" fill="none" stroke-width="1"/><circle class="reveal-paper-line" cx="172" cy="54" r="24" fill="none" stroke-width="1"/><circle class="reveal-sheet" cx="172" cy="54" r="14"/><circle class="reveal-ink" cx="172" cy="54" r="3"/></g><g class="reveal-cherry-pair"><path class="reveal-paper-line" d="M146 61Q139 27 174 17Q188 32 194 65" fill="none" stroke-width="3.4" stroke-linecap="round"/><path class="reveal-sheet" d="M171 15Q188 0 206 17Q189 27 171 15Z"/><circle class="reveal-accent" cx="145" cy="64" r="19"/><circle class="reveal-accent" cx="195" cy="69" r="21"/><circle class="reveal-paper" cx="137" cy="57" r="4"/><circle class="reveal-paper" cx="185" cy="60" r="4"/></g>
        </Match>
        <Match when={p.th.id==='press'}>
          <g class="reveal-paper-back"><path class="reveal-sheet" d="M117 21 213 13 221 83 125 93Z"/><path class="reveal-ink-line" d="M126 32 205 27M130 39 205 34M133 78 207 73" stroke-width="1.5"/></g><g class="reveal-paper-front"><path class="reveal-ink" d="M109 24 219 25 226 90 112 87Z"/><path class="reveal-paper" d="M114 28 215 30 222 85 117 82Z"/><text class="reveal-ink reveal-stamp" x="123" y="48">press run</text><path class="reveal-ink-line" d="M123 55 158 56M123 60 158 61M123 65 158 66M123 70 158 71M123 75 158 76M166 55 212 56M166 60 212 61M166 65 212 66M166 70 212 71M166 75 212 76" stroke-width="1.1"/></g><g class="reveal-print-ticket"><path class="reveal-accent" d="M113 71 188 66 193 83 119 90Z"/><path class="reveal-paper-line" d="M125 76 174 72" stroke-width="2"/></g>
        </Match>
      </Switch>
    </svg>
    <span class="edition-reveal-line">{LINES[p.th.id]}</span>
  </div>;
}
