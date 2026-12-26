// Lyric in Edit: the note-based edit of a sung take happens in the clip pitch editor (one
// editor, not two). The button opens it on this track's selected audio clip, or its first one.
import { Show } from 'solid-js';
import type { Fx } from '../../api/types';
import { t } from '../../lib/i18n';
import * as A from '../../state/actions';
import { findFx, S } from '../../state/store';
import { U } from '../../state/ui';

/** The audio clips on the tracks that play into the insert holding effect `fxId`. */
export function vocalClips(fxId: number) {
  const m = findFx(fxId)?.m; if (!m) return [];
  const tracks = S.project.tracks.map((tr, i) => (tr.insert === m.id ? i : -1)).filter(i => i >= 0);
  return S.project.clips.filter(c => c.kind === 'audio' && tracks.includes(c.track));
}

export function LyricEdit(props: { fx: Fx }) {
  const clips = () => vocalClips(props.fx.id);
  const target = () => clips().find(c => U.sel.includes(c.id)) ?? clips()[0];
  return (
    <div class="ctlrow">
      <Show when={target()} fallback={<span class="lab">{t('c.lyric.noClip')}</span>}>
        {c => <button class="smallbtn" title={t('c.lyric.editTip')} onClick={() => A.openPitchEditor(c().id)}>{t('c.lyric.edit')}</button>}
      </Show>
    </div>
  );
}
