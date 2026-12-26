// The Playlist's own bar: the edit tools and Snap. They act on the Playlist only, so they sit in
// its header (over the track names) instead of the app bar. The phone view keeps Draw and Delete
// only: a finger places, moves and deletes clips; the rest needs a mouse and a keyboard.
import { Show } from 'solid-js';
import { t } from '../lib/i18n';
import { autoSnap, SNAP_DIVISIONS, SNAP_TRIPLETS, snapName } from '../lib/snap';
import * as A from '../state/actions';
import { compassOpen, toggleCompass } from '../state/compass';
import { toggleSessionView } from '../state/session';
import { isMobile } from '../state/mobile';
import { setU, U } from '../state/ui';
import { ChipSelect, SnapChip, ToolSeg } from '../ui/EditorBar';
import { ICONS } from '../ui/icons';
import { TOOL_HINT, TOOLS } from './Toolbar';

const PHONE_TOOLS = new Set(['draw', 'erase']);

export function PlaylistTools() {
  // a tool picked on a computer (Slice, Slip …) has no button on a phone: back to Draw
  if (isMobile() && !PHONE_TOOLS.has(U.tool)) setU('tool', 'draw');
  const tools = () => TOOLS.filter(([id]) => !isMobile() || PHONE_TOOLS.has(id));
  return (
    <div class="pltools" style={{ 'min-width': U.headW + 'px' }} onPointerDown={e => e.stopPropagation()}>
      <ToolSeg label={t('a.pl.toolsLabel')} size={15} sw={1.9} value={U.tool} onPick={id => setU('tool', id)}
        tools={tools().map(([id, key, title]) => ({ id, icon: ICONS[id], title: t(title) + ' (' + key + ') — ' + t(TOOL_HINT[id]) }))} />
      <Show when={!isMobile()}>
      <SnapChip value={U.snap} auto={autoSnap(U.bw)} unitName={snapName} options={SNAP_DIVISIONS} triplets={SNAP_TRIPLETS}
        onChange={v => A.setSnap(v)} />
      {/* what dragging a clip edge does (FL's stretch switch, Shift+M) */}
      <ChipSelect label={t('a.pl.edges')} title={t(U.stretchMode ? 'a.pl.modeStretchTip' : 'a.pl.modeTrimTip')} value={U.stretchMode ? '1' : '0'}
        options={[[t('a.pl.modeTrim'), '0'], [t('a.pl.modeStretch'), '1']]} onChange={v => { if ((v === '1') !== U.stretchMode) A.toggleStretchMode(); }} />
      {/* Compass: sections, energy and DJ checks docked over the Playlist */}
      <button class={['chip', 'cmp-chip', { on: compassOpen() }]} aria-pressed={compassOpen() ? 'true' : 'false'} title={t('c.compass.tip')}
        onClick={() => toggleCompass()}>{t('c.compass.title')}</button>
      {/* the Session view (Tab); a clip dragged and held here switches to it, to drop into a slot */}
      <button class="chip" data-view-spring="session" title={t('a.pl.toSessionTip')} onClick={() => toggleSessionView()}>{t('a.pl.toSession')}</button>
      </Show>
    </div>
  );
}
