// What a singer needs at hand while Record is on: punching in line by line, their own mix (beat
// against voice), the level check, a double, ad-libs. Over the transport, only while Record waits
// for or takes the microphone. Lyrics are a sidebar, for who wants them.
import { createMemo, Show } from 'solid-js';
import { t } from '../lib/i18n';
import { setBalance } from '../state/actions';
import { pickBest } from '../state/bestParts';
import { activeComp } from '../state/comp';
import { checkLevel } from '../state/levelCheck';
import { toggleNotebook } from '../state/notebook';
import { engineer } from '../state/engineer';
import { punchIn } from '../state/redoLine';
import { leadTrack, stackVocal } from '../state/stackVocal';
import { S } from '../state/store';
import { U } from '../state/ui';
import { openVocal } from '../state/vocalChain';
import { vocalTarget, vocalTracks } from '../state/vocalRec';

/** Record is on and takes the microphone. */
export const singing = () => S.transport.rec && S.transport.recAudio && S.transport.recSource < 0;

/** The strip shows: while the microphone is on, and after a take, as long as its track is the armed one. */
export const stripShows = () => singing() || (!S.transport.playing && !!vocalTracks(S.project).find(v => v.sung && v.track.arm));

export function RecordStrip() {
  const lead = createMemo(() => leadTrack(S.project));
  const takes = () => { const i = lead(); const c = i < 0 ? null : activeComp(i); return c && c.comp.takes.length > 1 ? c.comp : null; };
  return (
    <div class="recstrip" role="group" aria-label={t('d.rs.title')}>
      <div class="recrow">
        <button class="punch" title={t('d.punch.tip')} onClick={() => void punchIn()}>{t(U.playing ? 'd.punch.next' : 'd.punch.btn')} <kbd>⇧R</kbd></button>
        <Show when={!U.playing && lead() >= 0}><button class="smallbtn eng" title={t('d.eng.tip')} onClick={() => void engineer()}>{t('d.eng.btn')} <kbd>⇧N</kbd></button></Show>
        <Show when={vocalTarget(S.project)}><button class="smallbtn" title={t('d.vrec.changeTip')} data-change-style onClick={openVocal}>{t('d.vrec.change')}</button></Show>
        <label class="recbal" title={t('d.rs.balTip')}>
          <span>{t('d.rs.beat')}</span>
          <input type="range" min={-1} max={1} step={0.05} value={S.transport.balance ?? 0} aria-label={t('d.rs.bal')} title={t('d.rs.balTip')}
            onInput={e => { const v = +e.currentTarget.value; void setBalance(Math.abs(v) < 0.08 ? 0 : v); }} onDblClick={() => void setBalance(0)} />
          <span>{t('d.rs.me')}</span>
        </label>
        <Show when={!U.playing}>
          <button class="smallbtn" title={t('d.lvl.tip')} onClick={() => void checkLevel()}>{t('d.lvl.btn')}</button>
          <Show when={lead() >= 0}>
            <button class="smallbtn" title={t('d.stk.doubleTip')} onClick={() => void stackVocal('double')}>{t('d.stk.double')} <kbd>⇧D</kbd></button>
            <button class="smallbtn" title={t('d.stk.adlibTip')} onClick={() => void stackVocal('adlib')}>{t('d.stk.adlib')} <kbd>⇧A</kbd></button>
          </Show>
          <Show when={takes()}>{c => <button class="smallbtn" title={t('d.best.tip')} onClick={() => void pickBest(c().id)}>{t('d.best.btn')}</button>}</Show>
          <button class="smallbtn" title={t('d.rs.wordsTip')} onClick={toggleNotebook}>{t('d.rs.words')}</button>
        </Show>
      </div>
    </div>
  );
}
