// What a singer needs at hand while Record is on: their own mix (beat against voice), the level
// check, a double, ad-libs, the words. Over the transport, only while Record waits for or takes the
// microphone; the words stand large above it while the song runs.
import { createMemo, For, Show } from 'solid-js';
import { compiledSig } from '../lib/signatures';
import { t } from '../lib/i18n';
import { barOfBeat, isHeader, lineBars } from '../lib/notebook';
import { createSignal, onCleanup, onMount } from '../lib/reactive';
import { addFrameTask } from '../ui/frameLoop';
import { setBalance } from '../state/actions';
import { pickBest } from '../state/bestParts';
import { activeComp } from '../state/comp';
import { checkLevel } from '../state/levelCheck';
import { openNotebook, pages, pendingText } from '../state/notebook';
import { leadTrack, stackVocal } from '../state/stackVocal';
import { S } from '../state/store';
import { tele } from '../state/telemetry';
import { U } from '../state/ui';

/** Record is on and takes the microphone. */
export const singing = () => S.transport.rec && S.transport.recAudio && S.transport.recSource < 0;

/** The words from bar `bar` on: the line now and the next two (null: no page has words there). */
export function wordsAt(ps: readonly { id: number; text: string; startBar: number }[], bar: number): string[] | null {
  for (const p of ps) {
    const text = pendingText(p.id) ?? p.text, lines = text.split('\n'), bars = lineBars(text, p.startBar), i = bars.indexOf(bar);
    if (i < 0) continue;
    const rest = lines.slice(i + 1).filter(l => l.trim() && !isHeader(l)).slice(0, 2);
    if (lines[i].trim() || rest.length) return [lines[i].trim(), ...rest.map(l => l.trim())];
  }
  return null;
}

export function RecordStrip() {
  const [bar, setBar] = createSignal<number | null>(null);
  onMount(() => onCleanup(addFrameTask(() => {
    const b = tele.frame.playing ? barOfBeat(tele.frame.beat, compiledSig(S.project.sigPoints)) ?? 1 : null;
    if (b !== bar()) setBar(b);
  })));
  const words = createMemo(() => { const b = bar(); return b == null ? null : wordsAt(pages(), b); });
  const written = () => pages().some(p => p.text.trim());
  const lead = createMemo(() => leadTrack(S.project));
  const takes = () => { const i = lead(); const c = i < 0 ? null : activeComp(i); return c && c.comp.takes.length > 1 ? c.comp : null; };
  return (
    <div class="recstrip" role="group" aria-label={t('d.rs.title')}>
      <Show when={words()}>{w => (
        <div class="recwords" aria-live="off">
          <For each={w()}>{(line, i) => <div class={{ now: i() === 0 }}>{line || '·'}</div>}</For>
        </div>
      )}</Show>
      <div class="recrow">
        <label class="recbal" title={t('d.rs.balTip')}>
          <span>{t('d.rs.beat')}</span>
          <input type="range" min={-1} max={1} step={0.05} value={S.transport.balance ?? 0} aria-label={t('d.rs.bal')} title={t('d.rs.balTip')}
            onInput={e => { const v = +e.currentTarget.value; void setBalance(Math.abs(v) < 0.08 ? 0 : v); }} onDblClick={() => void setBalance(0)} />
          <span>{t('d.rs.me')}</span>
        </label>
        <Show when={!U.playing}>
          <button class="smallbtn" title={t('d.lvl.tip')} onClick={() => void checkLevel()}>{t('d.lvl.btn')}</button>
          <Show when={lead() >= 0}>
            <button class="smallbtn" title={t('d.stk.doubleTip')} onClick={() => void stackVocal('double')}>{t('d.stk.double')}</button>
            <button class="smallbtn" title={t('d.stk.adlibTip')} onClick={() => void stackVocal('adlib')}>{t('d.stk.adlib')}</button>
          </Show>
          <Show when={takes()}>{c => <button class="smallbtn" title={t('d.best.tip')} onClick={() => void pickBest(c().id)}>{t('d.best.btn')}</button>}</Show>
          <button class="smallbtn" title={t('d.rs.wordsTip')} onClick={openNotebook}>{t(written() ? 'd.rs.words' : 'd.rs.write')}</button>
        </Show>
      </div>
    </div>
  );
}
