// The window-opening half of Locate (#416): what it takes to have the surface owning a
// target on the screen. Kept apart from `locate.ts` so the signal module stays
// dependency-light (the surfaces themselves import it). The pulse is order-free — a surface
// mounted after the pulse was raised still sees it — so opening and ringing don't choreograph.
import { fxIn } from '../lib/fxTree';
import type { AutoTarget } from '../api/types';
import { openEditor, openPlug, plugFront, plugSettings, showPlugs } from './actions';
import { showInsert } from './mixView';
import { flipToSettings } from './pluginHeader';
import { chanById, openRack } from './pattern';
import { revealInPlaylist } from './ui';
import { win } from './winOrder';
import { showInstrumentPage, toggleChannelWindow } from '../views/ChannelWindow';
import { expandFxSections } from '../views/FxWindow';
import { showKeysFace } from '../views/KeysPanel';
import { showSynthParam } from '../views/SynthPanel';
import { showHybridParam } from '../views/HybridPanel';
import { findFx, S } from './store';

/** Bring the surface owning `target` onto the screen (idempotent: an open window stays, a
 *  shown mixer strip just scrolls into view). A target with no window of its own — a rack
 *  row's fader, a track header's volume — only makes sure its panel is showing. */
export function openLocateSurface(target: AutoTarget): void {
  switch (target.kind) {
    // a global link's selected-channel target follows the rack's selection: the rack is
    // its surface (the pulse rings the selected channel's own control, resolved by the row)
    case 'selChanVol': case 'selChanPan':
      openRack();
      break;
    case 'insertVol': case 'insertPan': case 'insertWidth': case 'insertEq':
      showInsert(target.id); // opens the mixer when hidden, selects the strip, scrolls it into view
      break;
    case 'fx': case 'plugin':
      // StinStudio's window holds the controls (a native plugin window shows none) — the gear's
      // "settings" swap, then untuck and raise so the pulse is actually visible. A parameter
      // under a collapsed Advanced section is not mounted: expand the sections first.
      expandFxSections(target.fxId);
      plugSettings(target.fxId);
      showPlugs();
      plugFront(target.fxId);
      break;
    case 'mix': {
      // the mix knob's home is the mixer slot (an effect window's MIX header is only on the
      // wet/dry types; a plugin's mix lives in its own native window, no DOM knob anywhere)
      const ins = S.project.inserts.find(i => !!fxIn(i, target.fxId));
      if (ins) showInsert(ins.id);
      break;
    }
    case 'pluginInst':
      // the parameter list lives in the settings view; flipToSettings opens the window if
      // needed, flips it back from the plugin's own window if that had it
      void flipToSettings(target.chanId, id => toggleChannelWindow(id, true));
      break;
    case 'synth': case 'keys': case 'musicBox': case 'resonator':
      if (win()?.id !== target.chanId) toggleChannelWindow(target.chanId); // open, never toggle shut
      // the Functions page hides the instrument's controls (display: none): back to the instrument
      showInstrumentPage();
      // the knob must be mounted for the pulse to reach it: a synth param sits on one of the
      // panel's tabs (the preset browser covers them all), a Keys param on the face, not the
      // library — both openers put the panel where the knob is
      if (target.kind === 'synth') { if (chanById(target.chanId)?.kind === 'hybrid') showHybridParam(target.param); else showSynthParam(target.param); }
      if (target.kind === 'keys') showKeysFace();
      break;
    case 'stinMacro':
      if (findFx(target.owner)?.f.rack) { openPlug(target.owner); break; }
      if (win()?.id !== target.owner) toggleChannelWindow(target.owner);
      showInstrumentPage();
      break;
    case 'chanVol': case 'chanPan':
      openRack();
      break;
    case 'trackVol': {
      const i = S.project.tracks.findIndex(tr => tr.id === target.id);
      if (i >= 0) revealInPlaylist(i, 0); // the lane header scrolls into view; no view switch
      break;
    }
    case 'clipGain': case 'clipPan':
      openEditor(target.id); // the sample editor is the only honest surface for a clip's gain/pan
      break;
  }
}
