// Original two-ink editorial illustrations. No external photos, IP, or runtime canvas drawing.
// The same artwork is a small cover vignette and the large quiet-area poster.
import { Match, Switch } from 'solid-js';
import type { ThemeDef } from './theme';

export function EditionArt(p: { id: ThemeDef['id']; class: string; compact?: boolean }) {
  return <svg class={p.class} viewBox={p.compact ? '8 4 164 160' : '0 0 180 230'} aria-hidden="true">
    <Switch>
      <Match when={p.id==='candy'}>
        <path class="art-sheet" d="M8 32 159 8 174 186 30 218 3 151Z"/>
        <path class="art-fill" d="M4 59 108 22 168 147 44 199Z"/>
        <path class="art-paper" d="M9 143 140 126 165 208 28 225Z"/>
        <g class="art-drift" transform-origin="center">
          <path class="art-ink" d="M119 61 133 121 139 120 126 59Z"/>
          <circle class="art-ink" cx="119" cy="40" r="31"/>
          <circle class="art-paper" cx="119" cy="40" r="27"/>
          <path class="art-second-line" d="M119 16C149 16 148 57 120 61S91 29 117 25 135 53 116 52 109 35 120 36" stroke-width="6" fill="none" stroke-linecap="round"/>
          <circle class="art-fill" cx="120" cy="40" r="4"/>
        </g>
        <g class="art-float">
          <path class="art-ink" d="M13 58 46 72 67 65 115 78 130 60 147 89 139 111 151 132 119 128 99 145 49 131 31 148 6 117 19 98Z"/>
          <path class="art-sheet" d="M17 66 46 83 39 124 13 118 27 98Z"/>
          <path class="art-sheet" d="M115 86 139 69 139 97 132 107 144 125 113 118Z"/>
          <path class="art-paper" d="M43 78 68 69 118 86 112 126 93 140 40 124Z"/>
          <path class="art-fill" d="M44 83 63 73 59 130 43 124ZM101 81 116 86 111 121 95 137Z"/>
          <path class="art-second" d="M61 91 98 99 94 124 60 115Z"/>
          <text class="art-paper art-mini" x="77" y="103" text-anchor="middle" rotate="8" font-size="8">sugar</text>
          <text class="art-paper art-mini" x="76" y="113" text-anchor="middle" rotate="8" font-size="8">rush</text>
        </g>
        <g transform="translate(17 157) rotate(-8 25 20)">
          <path class="art-ink" d="M8 0 15 8 34 8 43 0 44 21 40 32 10 32 4 22Z"/>
          <path class="art-fill" d="M12 10H36V29H12Z"/>
          <path class="art-paper" d="M15 15H33V24H15Z"/>
          <text class="art-ink art-tiny" x="24" y="21" text-anchor="middle" font-size="6">loop</text>
        </g>
        <path class="art-second" d="M69 169 157 156 169 190 79 207Z"/>
        <text class="art-paper art-note" x="118" y="181" text-anchor="middle" rotate="-5">one more</text>
        <text class="art-paper art-note" x="119" y="194" text-anchor="middle" rotate="-5">loop.</text>
        <path class="art-ink" opacity=".55" d="M10 48 13 43 17 46 14 51ZM165 76 171 72 173 78 168 82ZM47 207 51 214 41 217Z"/>
      </Match>
      <Match when={p.id==='burnt'}>
        <path class="art-fill" d="M5 22 34 12 59 22 90 6 105 18 154 17 172 51 165 87 177 142 159 171 167 206 123 222 78 213 32 226 17 198 4 163 13 132 2 86Z"/>
        <path class="art-ink" d="M7 22 34 12 59 22 90 6 105 18 154 17 161 30 148 31 140 24 104 32 92 17 60 34 36 24 14 37Z"/>
        <path class="art-paper" d="M31 49 148 41 157 172 98 202 22 185 25 137 15 96Z"/>
        <path class="art-ink" d="M150 41 157 172 98 202 92 188 111 184 141 164 137 135 146 119 137 91 144 72Z" opacity=".89"/>
        <g class="art-drift">
          <circle class="art-ink" cx="82" cy="92" r="43"/>
          <circle class="art-paper-line" cx="82" cy="92" r="35" fill="none" stroke-width="1.2"/>
          <circle class="art-paper-line" cx="82" cy="92" r="28" fill="none" stroke-width="1.2"/>
          <circle class="art-fill" cx="82" cy="92" r="16"/>
          <circle class="art-ink" cx="82" cy="92" r="3"/>
          <path class="art-paper" d="M42 77 55 55 70 51 65 57 55 63 52 76Z"/>
          <path class="art-fill" d="M110 112 117 120 105 130 98 121Z"/>
        </g>
        <g class="art-float">
          <path class="art-ink" d="M18 128 101 146 89 202 8 184Z"/>
          <path class="art-fill" d="M16 130 87 145 78 186 7 172Z"/>
          <path class="art-paper" d="M24 142 79 154 72 175 18 162Z"/>
          <text class="art-ink art-note" x="48" y="159" text-anchor="middle" rotate="9">let it</text>
          <text class="art-ink art-note" x="47" y="170" text-anchor="middle" rotate="9">cook.</text>
          <path class="art-paper" d="M113 136 120 139 94 187 88 183Z"/>
          <path class="art-ink" d="M117 126 125 128 122 141 111 137Z"/>
          <path class="art-fill" d="M118 125Q110 114 122 98Q122 112 131 116Q141 126 127 133Z"/>
        </g>
        <path class="art-ink-line" d="M119 103Q107 91 122 79T123 54Q113 40 130 32" fill="none" stroke-width="1.5" stroke-linecap="round"/>
        <g class="art-ink" opacity=".8"><circle cx="22" cy="37" r="2"/><circle cx="156" cy="105" r="2.3"/><circle cx="132" cy="209" r="2"/><path d="M13 197l5-5 3 7-5 2zM167 80l5-6 0 9z"/></g>
      </Match>
      <Match when={p.id==='press'}>
        <path class="art-sheet" d="M3 21 155 9 174 184 138 217 19 216Z"/>
        <g class="art-drift">
          <path class="art-paper" d="M16 12 151 22 142 162 124 171 18 159Z"/>
          <path class="art-ink-line" d="M25 33 142 41M25 36 142 44" fill="none" stroke-width="1"/>
          <text class="art-ink art-headline" x="25" y="57" rotate="4">newsprint.</text>
          <text class="art-ink art-tiny" x="26" y="70" rotate="4" font-size="6">vol. 01 / late edition</text>
          <g class="art-ink-line" opacity=".67" fill="none" stroke-width="1.4">
            <path d="M26 79 72 82M26 85 67 88M26 91 71 94M26 97 64 100M26 103 70 106M26 109 58 112M26 117 70 120M26 123 62 126M26 131 68 134"/>
            <path d="M84 81 134 85M84 88 134 92M84 95 128 99M84 102 134 106M84 109 131 113M84 116 134 120M84 123 127 127M84 130 133 134"/>
          </g>
          <path class="art-ink" d="M78 76 133 81 129 119 76 115Z"/>
          <path class="art-paper" d="M82 109Q80 85 103 85T125 111L119 110Q118 93 103 93 89 93 89 110Z"/>
          <path class="art-paper" d="M83 105 92 103 96 117 86 119ZM123 105 114 103 110 117 120 119Z"/>
        </g>
        <g class="art-float">
          <path class="art-ink" d="M5 151 143 133 169 177 27 201Z"/>
          <path class="art-paper" d="M13 154 143 142 159 175 30 194Z"/>
          <text x="30" y="164" class="art-ink art-note" rotate="-5">keep the mistakes</text>
          <text x="36" y="179" class="art-ink art-note" rotate="-5">that swing.</text>
          <path class="art-fill" d="M11 153 38 150 43 156 16 160Z"/>
        </g>
        <path class="art-ink-line" d="M6 4v10M1 9h10M169 205v12M163 211h12" fill="none" stroke-width="1.2"/>
        <path class="art-second" d="M96 203 167 196 172 217 101 226Z"/>
        <text class="art-paper art-mini" x="132" y="214" text-anchor="middle" font-size="8">press proof</text>
      </Match>
      <Match when={p.id==='afterdark'}>
        <path class="art-ink" d="M4 21 166 4 176 207 13 223Z"/>
        <path class="art-sheet" d="M8 28 167 9 160 101 105 121 18 109Z"/>
        <g class="art-drift">
          <path class="art-paper" d="M131 15A32 32 0 1 0 156 65 32 32 0 0 1 131 15Z"/>
          <circle class="art-paper" cx="96" cy="29" r="1.5"/><circle class="art-paper" cx="146" cy="78" r="1.5"/><circle class="art-paper" cx="65" cy="39" r="1.2"/>
          <path class="art-ink" d="M16 114 16 68 44 68 44 50 69 50 69 96 86 96 86 79 111 79 111 46 132 46 132 75 156 75 156 112Z"/>
          <g class="art-fill" opacity=".88"><path d="M21 76h7v9h-7ZM33 76h6v9h-6ZM21 92h7v9h-7ZM50 58h7v9h-7ZM58 73h6v8h-6ZM50 88h7v8h-7ZM92 87h6v12h-6ZM117 55h7v9h-7ZM117 69h7v8h-7ZM137 84h7v8h-7ZM147 97h6v7h-6Z"/></g>
          <path class="art-second" d="M25 112 160 108 160 117 25 121Z"/>
        </g>
        <g class="art-float">
          <path class="art-sheet" d="M11 123 156 113 167 170 22 186Z"/>
          <path class="art-ink" d="M18 129 148 120 158 164 33 179Z"/>
          <path class="art-paper-line" d="M20 131 146 122 155 162 35 175Z" fill="none" stroke-width="1.2"/>
          <text class="art-fill art-headline" x="85" y="144" text-anchor="middle" rotate="-3">02:17 am</text>
          <text class="art-paper art-mini" x="88" y="158" text-anchor="middle" rotate="-3" font-size="8">one more take</text>
        </g>
        <path class="art-fill" d="M26 192 151 176 166 213 42 225Z"/>
        <text class="art-ink art-note" x="96" y="205" text-anchor="middle" rotate="-4">late session</text>
        <path class="art-paper-line" d="M7 181 23 177M151 194 170 191M14 216 34 212" stroke-width="2" fill="none"/>
      </Match>
      <Match when={p.id==='lime'}>
        <path class="art-ink" d="M9 6 171 15 174 182 13 224 4 91Z"/>
        <path class="art-sheet" d="M8 12 157 5 173 156 22 188Z"/>
        <g class="art-drift">
          <circle class="art-ink" cx="84" cy="85" r="69"/>
          <circle class="art-fill" cx="84" cy="85" r="64"/>
          <circle class="art-paper" cx="84" cy="85" r="55"/>
          <circle class="art-sheet" cx="84" cy="85" r="50"/>
          <g class="art-ink-line" stroke-width="2.5"><path d="M84 35V135M34 85H134M49 50l70 70M49 120l70-70"/></g>
          <circle class="art-ink" cx="84" cy="85" r="15"/><circle class="art-fill" cx="84" cy="85" r="6"/>
          <circle class="art-ink-line" cx="84" cy="85" r="58" fill="none" stroke-width="1.4"/>
        </g>
        <g class="art-float">
          <path class="art-ink" d="M13 152 164 123 176 171 25 204 29 190 18 185 23 174 10 169Z"/>
          <path class="art-fill" d="M19 155 160 130 169 168 29 196Z"/>
          <path class="art-ink-line" d="M125 138 135 177" stroke-dasharray="2 3" stroke-width="1.5"/>
          <text x="25" y="169" class="art-ink art-headline" rotate="-10">acid test</text>
          <text x="33" y="185" class="art-ink art-mini" rotate="-10" font-size="8">sound system / 01</text>
          <path class="art-ink" d="M140 139h2v23h-2zM144 139h1v22h-1zM148 139h3v22h-3zM154 139h1v22h-1z"/>
        </g>
        <path class="art-paper-line" d="M8 212H166M8 216H166" stroke-width="1" fill="none"/>
      </Match>
      <Match when={p.id==='cobalt'}>
        <path class="art-ink" d="M5 5H175V219L10 225Z"/>
        <path class="art-sheet" d="M12 14H168V209H12Z"/>
        <g class="art-ink-line" opacity=".38" stroke-width=".7" fill="none">
          <path d="M22 20V202M38 20V202M54 20V202M70 20V202M86 20V202M102 20V202M118 20V202M134 20V202M150 20V202M166 20V202M15 32H168M15 48H168M15 64H168M15 80H168M15 96H168M15 112H168M15 128H168M15 144H168M15 160H168M15 176H168M15 192H168"/>
        </g>
        <g class="art-drift">
          <circle class="art-ink" cx="88" cy="100" r="54"/>
          <circle class="art-paper-line" cx="88" cy="100" r="47" stroke-width="1" fill="none"/>
          <circle class="art-paper-line" cx="88" cy="100" r="35" stroke-width="1" fill="none"/>
          <circle class="art-fill" cx="88" cy="100" r="20"/>
          <circle class="art-ink" cx="88" cy="100" r="3"/>
          <path class="art-paper-line" d="M30 100H147M88 40V160" stroke-width=".9" stroke-dasharray="2 4" fill="none"/>
          <path class="art-second-line" d="M128 61 154 36H169" fill="none" stroke-width="1.5"/>
          <text class="art-ink art-tiny" x="115" y="29" font-size="6">33⅓ rpm</text>
        </g>
        <g class="art-float">
          <path class="art-ink-line" d="M15 167C42 135 66 211 102 176S156 147 157 174" stroke-width="7" stroke-linecap="round" fill="none"/>
          <path class="art-paper-line" d="M15 167C42 135 66 211 102 176S156 147 157 174" stroke-width="2" stroke-linecap="round" fill="none"/>
          <path class="art-second" d="M148 174h18v23h-18z"/><path class="art-ink" d="M153 197h8v13h-8z"/>
        </g>
        <path class="art-ink" d="M16 17H89V35H16Z"/><text class="art-paper art-mini" x="21" y="29" font-size="8">signal studies / 01</text>
      </Match>
      <Match when={p.id==='cherry'}>
        <path class="art-ink" d="M5 17 162 4 173 200 13 225Z"/>
        <path class="art-paper" d="M8 28 162 12 173 190 24 216Z"/>
        <path class="art-sheet" d="M12 44 152 28 168 157 23 199Z"/>
        <g class="art-drift">
          <circle class="art-ink" cx="118" cy="118" r="51"/>
          <circle class="art-paper-line" cx="118" cy="118" r="42" stroke-width="1.2" fill="none"/>
          <circle class="art-paper-line" cx="118" cy="118" r="34" stroke-width="1.2" fill="none"/>
          <circle class="art-fill" cx="118" cy="118" r="20"/>
          <text class="art-ink art-mini" x="118" y="115" text-anchor="middle" font-size="8">45</text><circle class="art-ink" cx="118" cy="122" r="3"/>
        </g>
        <g class="art-float">
          <path class="art-ink-line" d="M54 87Q44 41 92 24Q94 52 121 67M92 24Q107 29 126 19" fill="none" stroke-width="5" stroke-linecap="round"/>
          <path class="art-ink" d="M91 27Q112 2 144 20Q116 41 91 27Z"/>
          <path class="art-second-line" d="M95 26 130 21" fill="none" stroke-width="1"/>
          <path class="art-ink" d="M20 99Q25 76 45 79Q60 65 76 80Q98 98 83 119Q62 145 35 130Q15 120 20 99Z"/>
          <path class="art-fill" d="M27 98Q32 84 47 87Q60 74 73 86Q91 99 79 116Q61 136 39 125Q23 116 27 98Z"/>
          <path class="art-paper-line" d="M34 101Q37 92 45 94" fill="none" stroke-width="3.5" stroke-linecap="round"/>
          <path class="art-ink" d="M94 73Q98 59 115 60Q133 50 144 67Q156 84 144 99Q127 121 106 109Q85 98 94 73Z"/>
          <path class="art-fill" d="M100 75Q103 65 117 67Q131 58 140 72Q149 86 138 97Q124 112 110 103Q95 95 100 75Z"/>
        </g>
        <path class="art-ink" d="M13 157 152 171 154 199 17 186Z"/>
        <text class="art-paper art-note" x="31" y="171" rotate="6">side a / repeat</text>
        <text class="art-fill art-mini" x="34" y="183" rotate="6" font-size="8">sweet on the needle.</text>
      </Match>
      <Match when={p.id==='gold'}>
        {/* The gold pressing: an oversized disc, cut-paste type and a runout ticket, not a framed plaque. */}
        <path class="art-ink" d="M4 7 171 2 177 216 12 227Z"/>
        <path class="art-paper" d="M5 21 170 9 176 155 14 177Z"/>
        <path class="art-sheet" d="M5 21 76 14 91 167 14 177Z"/>
        <g class="art-drift">
          <circle class="art-ink" cx="119" cy="91" r="62"/>
          <circle class="art-fill" cx="119" cy="91" r="56"/>
          <path class="art-paper" opacity=".92" d="M119 35A56 56 0 0 1 162 55L128 83 119 91 102 38Z"/>
          <path class="art-second" opacity=".68" d="M119 91 172 107A56 56 0 0 1 141 143L119 108Z"/>
          <g class="art-second-line" fill="none" stroke-width=".8" opacity=".74"><circle cx="119" cy="91" r="53"/><circle cx="119" cy="91" r="49"/><circle cx="119" cy="91" r="45"/><circle cx="119" cy="91" r="40"/><circle cx="119" cy="91" r="35"/><circle cx="119" cy="91" r="29"/></g>
          <circle class="art-ink" cx="119" cy="91" r="23"/><circle class="art-paper" cx="119" cy="91" r="18"/><circle class="art-ink" cx="119" cy="91" r="3"/>
          <text class="art-ink art-tiny" x="119" y="86" text-anchor="middle" font-size="6">stinstudio</text>
          <text class="art-ink art-tiny" x="119" y="103" text-anchor="middle" font-size="6">side a</text>
        </g>
        <g class="art-float">
          <path class="art-fill" d="M5 37 79 32 82 61 9 65Z"/>
          <text class="art-ink art-headline" x="13" y="54" rotate="-4">24k</text>
          <path class="art-paper" d="M12 66 88 60 93 91 16 96Z"/>
          <text class="art-ink art-headline" x="18" y="85" rotate="-4">press</text>
          <path class="art-ink" d="M12 103 77 97 84 123 18 129Z"/>
          <text class="art-fill art-note" x="20" y="117" rotate="-4">first cut.</text>
        </g>
        <path class="art-fill" d="M11 157 175 141 177 180 15 197Z"/>
        <path class="art-ink-line" d="M110 149 114 186" stroke-width="1" stroke-dasharray="2 3"/>
        <text class="art-ink art-note" x="22" y="171" rotate="-5">master cut / 001</text>
        <text class="art-ink art-mini" x="25" y="183" rotate="-5" font-size="8">made to be heard.</text>
        <path class="art-ink" d="M119 156h2v22h-2zM124 156h1v22h-1zM129 156h3v22h-3zM136 156h1v22h-1zM140 156h2v22h-2zM146 156h4v22h-4zM154 156h1v22h-1zM159 156h2v22h-2z"/>
        <text class="art-paper art-note" x="22" y="212">the archive / side a</text>
      </Match>
    </Switch>
  </svg>;
}
