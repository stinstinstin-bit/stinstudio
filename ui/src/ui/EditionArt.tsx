// The workspace uses the very same approved photo-print cutouts as the opening selector.
// Two independent compositions per edition: compact masthead and full sidebar poster.
import { Match, Switch } from 'solid-js';
import type { ThemeDef } from './theme';
import { EDITION_COPY } from './editionCopy';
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


export function EditionArt(p: { id: ThemeDef['id']; class: string; compact?: boolean }) {
  const label=()=>EDITION_COPY[p.id];
  return <svg class={p.class+' edition-photocut'} viewBox={p.compact ? '8 4 164 160' : '0 0 180 230'} aria-hidden="true" data-photo-edition={p.id}>
    <Switch>
      <Match when={p.id==='candy'}>
        <path class="art-sheet" opacity=".47" d="M4 35 155 7 178 146 25 184Z"/>
        <path class="art-fill" opacity=".33" d="M8 72 169 37 175 199 19 213Z"/>
        <g class="art-drift"><image href={wrapperLeft} x="0" y="62" width="108" height="83" transform="rotate(-7 54 103)"/><image href={wrapperRight} x="84" y="81" width="94" height="71" transform="rotate(9 131 116)"/><image href={candyCenter} x="30" y="73" width="108" height="105" transform="rotate(-7 84 125)"/></g>
        <g class="art-float"><image href={lollipop} x="62" y="4" width="117" height="129" transform="rotate(10 120 68)"/></g>
      </Match>
      <Match when={p.id==='burnt'}>
        <path class="art-fill" opacity=".36" d="M9 14 162 2 171 201 13 213Z"/>
        <g class="art-drift"><image href={burntFlyer} x="11" y="9" width="152" height="165" transform="rotate(-5 87 91)"/></g>
        <g class="art-float"><image href={match} x="78" y="55" width="100" height="116" transform="rotate(-8 128 113)"/></g>
      </Match>
      <Match when={p.id==='press'}>
        <path class="art-sheet" opacity=".55" d="M4 12 167 19 176 199 10 220Z"/>
        <g class="art-drift"><svg x="4" y="28" width="77" height="151" viewBox="133 0 133 260" {...{transform:'rotate(-12 42 103)'}}><image href={newspaper} width="266" height="260"/></svg></g>
        <g class="art-float"><image href={newspaper} x="37" y="14" width="138" height="169" transform="rotate(8 106 98)"/></g>
      </Match>
      <Match when={p.id==='afterdark'}>
        <path class="art-ink" opacity=".65" d="M5 14 173 2 176 184 7 200Z"/>
        <g class="art-drift"><image href={moon} x="61" y="6" width="104" height="104"/></g>
        <g class="art-float"><image href={city} x="2" y="49" width="176" height="120"/><path class="art-fill" d="M51 155 160 150 164 168 53 174Z"/><text class="art-ink art-note" x="62" y="166">02:17 am</text></g>
      </Match>
      <Match when={p.id==='lime'}>
        <path class="art-sheet" opacity=".39" d="M8 9 167 21 178 175 12 210Z"/>
        <g class="art-drift"><image href={limeLeft} x="5" y="11" width="101" height="122" transform="rotate(-10 55 72)"/></g>
        <g class="art-float"><image href={limeRight} x="79" y="57" width="103" height="121" transform="rotate(10 130 117)"/></g>
      </Match>
      <Match when={p.id==='cobalt'}>
        <path class="art-sheet" opacity=".4" d="M6 18 170 6 174 205 19 218Z"/>
        <g class="art-drift"><image href={blueprint} x="4" y="6" width="163" height="149" transform="rotate(-6 85 80)"/></g>
        <g class="art-float"><image href={cable} x="65" y="61" width="113" height="117" transform="rotate(11 121 119)"/></g>
      </Match>
      <Match when={p.id==='cherry'}>
        <path class="art-sheet" opacity=".42" d="M12 5 163 19 177 197 4 215Z"/>
        <g class="art-drift"><image href={cherryDisc} x="1" y="6" width="142" height="144"/></g>
        <g class="art-float"><image href={cherries} x="70" y="34" width="108" height="123" transform="rotate(8 124 95)"/></g>
      </Match>
      <Match when={p.id==='gold'}>
        <path class="art-sheet" opacity=".36" d="M9 4 173 15 178 207 4 216Z"/>
        <g class="art-drift"><image href={goldDisc} x="12" y="7" width="156" height="159"/></g>
        <g class="art-float"><path class="art-ink" d="M82 132 170 118 177 145 91 161Z"/><path class="art-paper" d="M86 134 168 121 173 143 94 157Z"/><text class="art-ink art-note" x="98" y="147" rotate="-7">24k</text><path class="art-ink-line" d="M139 129 142 147M145 128 148 146M150 126 153 145M156 126 159 144" stroke-width="1.5"/></g>
      </Match>
      <Match when={p.id==='dark'}><g class="art-drift"><image href={blackDisc} x="51" y="7" width="125" height="128"/></g><g class="art-float"><image href={blackSleeve} x="5" y="34" width="130" height="132" transform="rotate(-5 70 100)"/></g></Match>
      <Match when={p.id==='light'}><g class="art-drift"><image href={whiteDisc} x="51" y="7" width="125" height="128"/></g><g class="art-float"><image href={whiteSleeve} x="5" y="34" width="130" height="132" transform="rotate(-5 70 100)"/></g></Match>
    </Switch>
    {!p.compact && <g class="art-editorial-caption"><path class="art-paper" opacity=".92" d="M7 184 172 173 174 204 12 215Z"/><text class="art-ink art-editorial-title" x="17" y="196" rotate="-3">{label().title}</text><text class="art-ink art-editorial-detail" x="18" y="208" rotate="-3">{label().detail}</text></g>}
  </svg>;
}
