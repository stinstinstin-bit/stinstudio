// Workspaces are personal UI layouts, never project edits or an audio transport command.
import { batch } from '../lib/reactive';
import { defaultDock, defaultSizes, defaultHomes, removePane, findPane, type DockLayout, type PaneSizes, type DockHomes } from '../lib/dock';
import { parseLayout } from '../lib/layout';
import { U, setU, say, closeDeviceDock, type WorkspaceProfile, type UiState } from './ui';
import { leaveMixView } from './mixView';
import { closeRack, closeRoll, openRack, openRoll, selChan, curPat } from './pattern';
import { rawOf } from './store';
import { t, type TranslationKey } from '../lib/i18n';

const KEY = 'wave.workspaceProfiles';
export const PROFILES = ['custom','beat','record','mix'] as const;
const labels: Record<WorkspaceProfile, TranslationKey> = { custom: 'd.ws.custom', beat: 'd.ws.beat', record: 'd.ws.record', mix: 'd.ws.mix' };
export const profileName = (p: WorkspaceProfile) => t(labels[p]);
interface Saved {
  pickOpen: boolean; pickW: number; browserTab: UiState['browserTab']; mixMin: boolean;
  dock: DockLayout; paneSize: PaneSizes; dockHome: DockHomes;
  rackOpen: boolean; rollOpen: boolean; deviceDock: boolean; deviceDockH: number; deviceRestoreMixer: boolean;
}
const initial = (p: WorkspaceProfile): Saved => ({
  pickOpen: p === 'custom' || p === 'beat', pickW: p === 'beat' ? 240 : 220,
  browserTab: p === 'beat' ? 'library' : 'patterns',
  mixMin: p === 'beat' || p === 'record',
  dock: defaultDock(), paneSize: { ...defaultSizes(), mix: { w: 460, h: p === 'mix' ? 270 : 300 } }, dockHome: defaultHomes(),
  rackOpen: false, rollOpen: false, deviceDock: p !== 'custom', deviceRestoreMixer: false, deviceDockH: p === 'mix' ? 280 : p === 'record' ? 360 : 440,
});
function parseSaved(v: unknown, fallback: Saved): Saved {
  if (!v || typeof v !== 'object') return fallback;
  const p = parseLayout(JSON.stringify(v)), o = v as Partial<Saved>;
  return {
    pickOpen: p.pickOpen ?? fallback.pickOpen, pickW: p.pickW ?? fallback.pickW, browserTab: p.browserTab ?? fallback.browserTab,
    mixMin: p.mixMin ?? fallback.mixMin, dock: p.dock ?? fallback.dock, paneSize: p.paneSize ?? fallback.paneSize, dockHome: p.dockHome ?? fallback.dockHome,
    rackOpen: typeof o.rackOpen === 'boolean' ? o.rackOpen : fallback.rackOpen, rollOpen: typeof o.rollOpen === 'boolean' ? o.rollOpen : fallback.rollOpen,
    deviceDock: p.deviceDock ?? fallback.deviceDock, deviceRestoreMixer: p.deviceRestoreMixer ?? false, deviceDockH: p.deviceDockH ?? fallback.deviceDockH,
  };
}
function allSaved(): Partial<Record<WorkspaceProfile, Saved>> { try { const x = JSON.parse(localStorage.getItem(KEY) ?? '{}'); return x && typeof x === 'object' && !Array.isArray(x) ? x : {}; } catch { return {}; } }
function snapshot(): Saved { return {
  pickOpen: U.pickOpen, pickW: U.pickW, browserTab: U.browserTab, mixMin: U.mixMin,
  dock: rawOf(U.dock), paneSize: rawOf(U.paneSize), dockHome: rawOf(U.dockHome),
  rackOpen: !!U.rackWin, rollOpen: !!U.rollWin, deviceDock: U.deviceDock, deviceDockH: U.deviceDockH, deviceRestoreMixer: U.deviceRestoreMixer,
}; }
function storeProfile(p: WorkspaceProfile, s: Saved) { try { localStorage.setItem(KEY, JSON.stringify({ ...allSaved(), [p]: s })); } catch { /* private window */ } }
/** Save on leaving, restore the chosen layout. Don't alter detached windows or song selection. */
export function switchWorkspace(p: WorkspaceProfile, reset = false) {
  leaveMixView();
  if (!reset && U.workspaceProfile === p) return;
  if (!reset) storeProfile(U.workspaceProfile, snapshot());
  const next = reset ? initial(p) : parseSaved(allSaved()[p], initial(p));
  if (reset) storeProfile(p, next);
  const dock = U.detached.reduce((d, id) => removePane(d, id), next.dock);
  batch(() => {
    setU({ workspaceProfile: p, pickOpen: next.pickOpen, pickW: next.pickW, browserTab: next.browserTab,
      dock, paneSize: next.paneSize, dockHome: next.dockHome,
      mixMin: U.detached.includes('mix') ? U.mixMin : next.mixMin,
      deviceDock: next.deviceDock, deviceDockH: next.deviceDockH, deviceRestoreMixer: next.deviceRestoreMixer,
      deviceScope: p === 'record' || p === 'mix' || !selChan() ? 'insert' : 'channel', deviceEdit: p === 'record' || p === 'mix' ? 'effect' : 'instrument' });
    if (!U.detached.includes('rack')) { if (next.rackOpen && curPat()) openRack(); else closeRack(); }
    if (!U.detached.includes('roll')) { if (next.rollOpen && curPat() && selChan()) openRoll(); else closeRoll(); }
  });
  say(t('d.ws.switched', { name: profileName(p) }));
}
export function toggleDeviceDock() {
  // F9 Mix View retains the arrangement behind it; changing to the dock returns to that view.
  const wasMix = leaveMixView();
  if (wasMix || !U.deviceDock) {
    // The default view gives the device the Mixer’s space, without losing the Mixer’s
    // geometry or selection. A user who explicitly opens Mixer can still show both.
    const hide = !U.mixMin && !U.detached.includes('mix') && findPane(U.dock, 'mix')?.edge === 'bottom';
    setU({ deviceDock: true, ...(hide ? { mixMin: true, deviceRestoreMixer: true } : {}), deviceScope: wasMix || !selChan() ? 'insert' : 'channel', deviceEdit: wasMix || !selChan() ? 'effect' : 'instrument' });
  } else closeDeviceDock();
}
