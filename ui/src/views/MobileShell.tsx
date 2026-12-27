// The browser demo on a phone (state/mobile.ts): one bar (PAT / SONG / MIX, transport, tempo) over
// one panel, sideways. PAT shows the Channel Rack, SONG the Playlist: the mode that says what Play
// plays is also the view, so there is no separate switch to find (FL ties them the same way when
// a click in the Playlist turns SONG on). MIX shows the Mixer over either and leaves the mode as
// it is; PAT or SONG goes back. They are the desktop panels, docked into the whole screen; the
// Piano roll, Browser and menus stay out. A channel's instrument (tap its name) and an effect (tap
// it in the Mixer) open as their desktop windows, one at a time, over the whole screen.
import { For, Show } from 'solid-js';
import { createSignal, effect, watch } from '../lib/reactive';
import { t } from '../lib/i18n';
import * as A from '../state/actions';
import { commit } from '../state/edit';
import { curPat, newPattern, openRack, patMode } from '../state/pattern';
import { S } from '../state/store';
import { setU, U } from '../state/ui';
import { clamp } from '../lib/format';
import { PanelBoundary, WindowBoundary } from '../ui/PanelBoundary';
import { setWin, win } from '../state/winOrder';
import { ChannelWindow } from './ChannelWindow';
import { FxWindow } from './FxWindow';
import { SampleEditor } from './SampleEditor';
import { ChannelRack } from './ChannelRack';
import { MixDockPane } from './Mixer';
import { Playlist } from './Playlist';

export function MobileShell() {
  // the rack is the PAT view: it comes back if anything closed it
  const [mix, setMix] = createSignal(false);
  effect(() => { if (!mix() && patMode() && curPat() && !U.rackWin) openRack(); });
  // the docked Mixer is never the collapsed bar
  effect(() => { if (mix() && U.mixMin) setU('mixMin', false); });
  const mode = (pat: boolean) => { setMix(false); A.switchMode(pat); };
  const view = () => (mix() ? 'mix' : patMode() ? 'pat' : 'song');
  const bpm = (d: number) => void commit([{ op: 'setBpm', bpm: clamp(Math.round(S.project.bpm) + d, 20, 999) }], 'Tempo');
  return (
    <div class="mobshell" data-testid="mobile-shell">
      <div class="mobbar">
        <div class="mobmode" role="tablist" title={t('a.tb.patSongTip')}>
          <button role="tab" class={['pat', { on: patMode(), shown: view() === 'pat' }]} aria-selected={view() === 'pat' ? 'true' : 'false'} aria-label={t('a.mn.rack')} onClick={() => mode(true)}>PAT</button>
          <button role="tab" class={['song', { on: !patMode(), shown: view() === 'song' }]} aria-selected={view() === 'song' ? 'true' : 'false'} aria-label={t('d.ui.pn.playlist')} onClick={() => mode(false)}>SONG</button>
          <button role="tab" class={['mix', { shown: view() === 'mix' }]} aria-selected={view() === 'mix' ? 'true' : 'false'} aria-label={t('a.mn.mixer')} onClick={() => setMix(true)}>MIX</button>
        </div>
        <button title={t('u.play')} class={['mobbtn', { play: U.playing || U.patPlaying }]} data-act="play" aria-label={t('a.tb.playSong')} onClick={() => void A.togglePlay()}>
          <svg width="18" height="18" viewBox="0 0 14 14"><path d="M3 1.5v11l9-5.5z" fill="currentColor" /></svg>
        </button>
        <button title={t('u.stop')} class="mobbtn" aria-label={t('a.tb.stopTip')} onClick={() => void A.stop(!(U.playing || U.patPlaying))}>
          <svg width="15" height="15" viewBox="0 0 12 12"><rect x="1" y="1" width="10" height="10" rx="1" fill="currentColor" /></svg>
        </button>
        <div class="mobbpm">
          <button title={t('u.tempoStep')} class="mobbtn" aria-label={t('d.web.mobile.slower')} onClick={() => bpm(-1)}>−</button>
          <span class="bpm" aria-label="BPM">{S.project.bpm.toFixed(0)}<small>BPM</small></span>
          <button title={t('u.tempoStep')} class="mobbtn" aria-label={t('d.web.mobile.faster')} onClick={() => bpm(1)}>+</button>
        </div>
      </div>
      <div class="mobbody">
        <Show when={!mix()} fallback={<div class="workrow"><PanelBoundary name={t('a.mn.mixer')}><MixDockPane /></PanelBoundary></div>}>
        <Show when={patMode()} fallback={<div class="workrow"><PanelBoundary name={t('d.ui.pn.playlist')}><Playlist /></PanelBoundary></div>}>
          <Show when={curPat()} fallback={
            <div class="mobempty"><p>{t('b.dk.noPattern')}</p><button title={t('u.newPattern')} class="smallbtn primary" onClick={() => { newPattern(); openRack(); }}>{t('b.dk.newPattern')}</button></div>
          }>
            <ChannelRack z={0} docked />
          </Show>
        </Show>
        </Show>
      </div>
      <div class="mobturn" role="status">{t('d.web.mobile.rotate')}</div>
    </div>
  );
}

/** The plugin windows of the phone view (App.tsx renders them only on a computer): the channel
 *  window, the sample editor and the effect windows, the last one opened alone over the screen. */
export function MobileWindows() {
  // opening one closes the others: there is room for one, and a stack hidden under it is a trap
  watch(() => win()?.id, id => { if (id != null) { if (U.plugs.length) setU('plugs', []); if (U.editor) A.closeEditor(); } });
  watch(() => U.editor?.z, z => { if (z != null) { if (U.plugs.length) setU('plugs', []); } });
  watch(() => U.plugs.length, (n, prev) => {
    if (!n || n <= (prev ?? 0)) return;
    if (n > 1) setU('plugs', [U.plugs[n - 1]]);
    if (win()) setWin(null);
    if (U.editor) A.closeEditor();
  });
  return (
    <div class="mobwins">
      <SampleEditor />
      <ChannelWindow />
      <For each={U.plugs}>{pw => (
        <WindowBoundary name={t('d.ui.pn.fx')} class="fxwin" geom={() => pw} z={1} front={() => A.plugFront(pw.fxId)} close={() => A.closePlug(pw.fxId)}
          closeTip={t('c.fx.close')} move={() => {}}>
          <FxWindow pw={pw} z={1} />
        </WindowBoundary>
      )}</For>
    </div>
  );
}
