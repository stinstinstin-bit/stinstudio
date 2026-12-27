// Crest in Master: its assistant (engine `crest_assist`). It listens to the whole song as it
// reaches Crest, sets the chain for the Style target and finds the drive that hits the
// Target; with Drop-aware on it measures only the song's Drop markers. Progress and Stop as the
// Master's listen; what it set is explained under the button.
import { For, Show } from 'solid-js';
import type { Fx } from '../../api/types';
import { t } from '../../lib/i18n';
import * as A from '../../state/actions';

export function CrestAssist(props: { fx: Fx }) {
  const prog = () => A.masterListening(props.fx.id);
  return (
    <div class="ctlrow msrow" data-crest-assist>
      <Show when={prog() == null} fallback={
        <>
          <div class="msprog" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((prog() ?? 0) * 100)}>
            <div class="msbar" style={{ width: `${Math.round((prog() ?? 0) * 100)}%` }} />
            <span>{t('c.ms.listening', { p: Math.round((prog() ?? 0) * 100) })}</span>
          </div>
          <button title={t('u.cancel')} class="smallbtn" onClick={() => A.masterListenCancel()}>{t('c.ms.cancel')}</button>
        </>
      }>
        <button class="smallbtn msgo" title={t('c.crest.assistTip')} onClick={() => void A.crestAssist(props.fx.id)}>{t('c.crest.assist')}</button>
      </Show>
      <Show when={A.crestAssistNotes(props.fx.id)}>
        {notes => <ul class="crest-notes"><For each={notes()}>{n => <li>{n}</li>}</For></ul>}
      </Show>
    </div>
  );
}
