import { armMidiCapture, captureMidi, clearMidiCapture } from '../state/captureMidi';
import { printEnter, printMove, printLeave } from '../ui/printHover';
import { skin } from '../lib/color';
import { PanelIcon, panels } from '../ui/PanelIcon';
import { DemoMessage } from '../ui/DownloadSynkopa';
import { isFullscreen, setFullscreen, toggleFullscreen } from '../state/fullscreen';
import { PROFILES, profileName, switchWorkspace, toggleDeviceDock } from '../state/workspaces';
import { openNebula } from '../state/nebula';
import { openDig } from '../state/dig';
import { curPat, newPattern, openRack, patMode, rackFloating, rollFloating, scrollPattern, toggleRackShown, toggleRollShown } from '../state/pattern';
import { patternMenu } from './patternShared';
import { openNewProject } from './NewProjectDialog';
import { G as guideState, openGuide } from '../state/guide';
import { FeatureTour, featureTourLabel, openFeatureTour } from './FeatureTour';
import { type TourDestination } from '../lib/featureTour';
import { openRoll } from '../state/pattern';
import { showMixer } from '../state/mixView';
import { openVocal } from '../state/vocalChain';
import { openStudioAssistant } from '../state/studioAssistant';
import { isMobile } from '../state/mobile';
import { openProjectInfo } from './ProjectInfo';
import { openStyles, styleFromReference } from './Styles';
import { APP_GLYPH as G } from '../ui/menuIcons';
import { drafts, forgetRecent, recent, recentLabels, refreshRecent } from '../state/recent';
import { samePath } from '../lib/paths';
import { openVisuals } from './Visuals';
import { openLive } from '../state/live';
import { mapSong } from '../state/stems';
import { lang, t, type TranslationKey } from '../lib/i18n';
import { scaleText, shiftOctave, setTypingLayout, setTypingOn, typingBase, typingLayout, togglePedal, typingOn, typingPedal, typingQ, typingZ } from '../state/typingKeys';
import { noteName } from '../lib/pitch';
import { prefs, setPref, UI_SCALES } from '../state/prefs';
import { RecordStrip, stripShows } from './RecordStrip';
import { hearLast, punchIn, redoLast } from '../state/redoLine';
import { engineer } from '../state/engineer';
import { stackVocal } from '../state/stackVocal';
import { vocalMenu } from '../state/vocalRec';
import { tempoLaneMenuItem } from '../state/tempoLaneView';
import { createMemo, For, Show } from 'solid-js';
import { createSignal, effect, onCleanup, onMount, watch } from '../lib/reactive';
import { be, isWebDemo } from '../api/backend';
import { notify } from '../state/notice';
import { baseName, clamp, fmtPos, TapTracker } from '../lib/format';
import { compiledSig } from '../lib/signatures';

/** Bar numbers follow the song's meters. */
const sigs = createMemo(() => compiledSig(S.project.sigPoints));
import * as A from '../state/actions';
import * as MK from '../state/markers';
import { commit, enqueue, Gesture, wheelEdit } from '../state/edit';
import { insName, S } from '../state/store';
import { curBeat, tele } from '../state/telemetry';
import { closeMenu, openMenu, openRename, say, setU, tucked, U, type MenuItem, type Tool } from '../state/ui';
import { anyTucked } from '../state/winOrder';
import { checkUpdates, showWhatsNew } from '../state/updates';
import { leaveMixView, toggleMixer, toggleMixView } from '../state/mixView';
import { toggleSessionView } from '../state/session';
import { dockMenu, resetLayout } from '../state/docking';
import { lensDock, toggleLensDock } from '../state/lensDock';
import { heldLabel, midiFlash, midiHeld, midiStatus } from '../state/midi';
import { track } from '../ui/drag';
import { addFrameTask } from '../ui/frameLoop';
import { Icon } from '../ui/icons';
import { UpdateChip } from './Updates';
import { GenerateChip } from './GenerateDialog';
import { AskButton, AskSlot, askAI } from './Ask';
import { shortcuts } from '../lib/shortcutList';
import { openAbout } from './About';
import { setCommandMenus, setPaletteOpen } from './Palette';
import { MissingChip } from './MissingAudio';
import { MiniKnob } from '../ui/Knob';
import { VOL_UNITY, type MetronomeSound } from '../api/types';
import { volText } from '../lib/format';
import { loadProgramVolume, programVolume, setProgramVolume } from '../state/programVolume';
import { bpmAt, compiledTempo } from '../lib/tempoLane';
import { masterClip, masterClipTip, resetMasterClip } from '../state/masterClip';
import { cpuBand, cpuText, resetUnderruns, underrunFlash, underruns } from '../state/underruns';
import { audioStatus, openAudioSettings } from '../state/audioWatch';
import { fitLevel, FIT_MAX, gridFits } from '../lib/toolbarFit';
import { KeyBadge } from './KeyBadge';
import { openFxPicker } from './FxPicker';
import { PosReadout, PreviewLine, SongPos } from './ToolbarParts';
import { shownPreview } from '../state/previewWave';
import { ChipBoundary, DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';

export const TOOLS: [Tool, string, TranslationKey][] = [
  ['draw', 'P', 'a.tb.toolDraw'], ['paint', 'B', 'a.tb.toolPaint'], ['erase', 'D', 'a.tb.toolErase'], ['mute', 'T', 'a.tb.toolMute'], ['slip', 'S', 'a.tb.toolSlip'], ['slice', 'C', 'a.tb.toolSlice'], ['select', 'E', 'a.tb.toolSelect'],
];
export const TOOL_HINT: Record<Tool, TranslationKey> = { draw: 'a.tb.hint_draw', paint: 'a.tb.hint_paint', erase: 'a.tb.hint_erase', mute: 'a.tb.hint_mute', slip: 'a.tb.hint_slip', slice: 'a.tb.hint_slice', select: 'a.tb.hint_select' };

const clampBpm = (v: number) => clamp(Math.round(v * 100) / 100, 20, 999);
const METRONOME_SOUNDS: [MetronomeSound, TranslationKey][] = [
  ['classic', 'a.tb.metroClassic'], ['wood', 'a.tb.metroWood'], ['softPulse', 'a.tb.metroSoftPulse'],
];

/** Keeps a bar's parts from overlapping: the least needed step aside as room runs out (lib/toolbarFit.ts). */
function fitBar(bar: () => HTMLElement, grid: () => HTMLElement) {
  // measured again when the bar's width or what it shows changes
  onMount(() => {
    const barEl = bar(), gridEl = grid();
    const apply = (n: number) => { for (let i = 1; i <= FIT_MAX; i++) barEl.classList.toggle('f' + i, i <= n); };
    const fits = () => gridFits(gridEl);
    let raf = 0;
    const refit = () => { raf = 0; if (barEl.isConnected && barEl.clientWidth > 0) fitLevel(apply, fits); };
    const later = () => { if (!raf) raf = requestAnimationFrame(refit); };
    // what ticks while playing (the position, the status line, the meters) never changes what fits
    const ticking = (n: Node) => !!(n.nodeType === 1 ? (n as Element) : n.parentElement)?.closest('.clock, .clockbox, .tbstatus, .midinote, .cpumeter, .inmeter, .songpos');
    const ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(later) : null;
    ro?.observe(barEl);
    const mo = typeof MutationObserver !== 'undefined' ? new MutationObserver(rs => { if (rs.some(r => !ticking(r.target))) later(); }) : null;
    mo?.observe(barEl, { childList: true, subtree: true, characterData: true });
    void document.fonts?.ready.then(later);
    later();
    onCleanup(() => { ro?.disconnect(); mo?.disconnect(); cancelAnimationFrame(raf); });
  });
}

/** The transport bar's height, px (styles.css `.tband`). */
export const TRANSPORT_H = 64;
/** The transport bar sits below everything while something covers the song (the Mix view, the Piano roll at full size). */
export const barBelow = () => U.mixView || (rollFloating() && U.rollMax && !tucked(U.rollWin?.z));

/**
 * The top bar: menus and search over the sidebar, the song's name, the views in the middle, the ways out on the right.
 * Each part sits behind its own error boundary: a failed part says so in its place; the others, the window buttons
 * (outside every part) and the drag areas keep working.
 */
/** Play in the top bar, only while a window lies over the transport's own Play button. */
function CoveredPlay() {
  const [covered, setCovered] = createSignal(false);
  let last = 0;
  onCleanup(addFrameTask(now => {
    if (now - last < 250) return;
    last = now;
    const r = document.querySelector('.tband [data-act="play"]')?.getBoundingClientRect();
    const top = r && r.width ? document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2) : null;
    setCovered(!!top?.closest('.win'));
  }));
  return (
    <Show when={covered()}>
      <button class="tbplay" title={t('a.tb.playSong')} aria-label={t('a.tb.playSong')} onClick={() => void A.togglePlay()}>
        <svg width="12" height="12" viewBox="0 0 12 12" fill="currentColor" aria-hidden="true"><path d={U.playing || U.patPlaying ? 'M2 1h3v10H2zM7 1h3v10H7z' : 'M2.500 1v10L11 6z'} /></svg>
      </button>
    </Show>
  );
}

export function Toolbar() {
  let barEl!: HTMLDivElement, gridEl!: HTMLDivElement;
  fitBar(() => barEl, () => gridEl);
  const win = be().win;
  const [maxed, setMaxed] = createSignal(false);
  onMount(() => {
    if (!win) return;
    const upd = () => win.isMaximized().then(setMaxed).catch(() => {});
    upd();
    let off: (() => void) | null = null;
    win.onResized(upd).then(u => { off = u; });
    onCleanup(() => off?.());
  });
  let lastDown = 0;
  const dragDown = (e: MouseEvent) => {
    if (!win || e.button !== 0) return;
    const el = e.target as HTMLElement;
    // Drag only from the bar itself or an element marked data-drag, never from a
    // child of one (the cells hold every button: closest() swallowed their clicks).
    if (el !== e.currentTarget && !el.hasAttribute('data-drag')) return;
    const now = performance.now();
    if (isFullscreen()) return; // nothing to drag or maximize: the window is the screen
    if (now - lastDown < 350) { lastDown = 0; void win.toggleMaximize(); return; }
    lastDown = now;
    void win.startDragging();
  };
  const wins = () => U.plugs.length + (rackFloating() ? 1 : 0) + (rollFloating() ? 1 : 0);
  /** A view's tab: lit while the view shows. */
  const Tab = (p: { on: boolean; act: () => void; tip: string; name: string; label: string; cls?: string }) => (
    <button class={'tab ' + (p.cls ?? '') + (p.on ? ' on' : '')} onClick={() => p.act()} title={p.tip} aria-label={p.name} aria-pressed={p.on ? 'true' : 'false'} onPointerEnter={printEnter} onPointerMove={printMove} onPointerLeave={printLeave}><span class="tab-label">{p.label}</span></button>
  );
  return (
    <div ref={barEl} class={['toolbar', { native: !!win }]} style={{ '--side': U.pickOpen && !U.mixView ? U.pickW + 'px' : '0px' }} onMouseDown={dragDown}>
      <div ref={gridEl} class="tbgrid" data-drag>
        <div class="tbc tbmenus" data-drag>
          <ChipBoundary name={t('d.ui.pn.menus')}>
            <MenuBar />
            <button class="cmdbtn" title={t('a.cmd.title') + ' (Ctrl+K)'} aria-label={t('a.cmd.title')} onClick={() => setPaletteOpen(true)}>
              <Icon d="M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0 M15 15l6 6" size={14} sw={1.8} />
            </button>
          </ChipBoundary>
        </div>
        <div class="tbc tbsong" data-drag>
          <ChipBoundary name={t('d.ui.pn.panels')}>
            <button class={['tbtn icon panelbtn', { on: U.pickOpen }]} onClick={() => setU('pickOpen', !U.pickOpen)} title={t('a.tb.browserTip')} aria-label={t('a.mn.browser')} aria-pressed={U.pickOpen ? 'true' : 'false'}>
              <PanelIcon name="browser" />
            </button>
            <span data-drag class="songName" title={S.path ?? t('a.tb.unsavedProj')}>{S.path ? baseName(S.path).replace(/\.(stinstudio|synkopa)$/i, '') : t('a.tb.untitled')}</span>
            <Show when={S.dirty}><span data-drag class="projName" title={(S.path ?? t('a.tb.unsavedProj')) + t('a.tb.unsavedChanges')}><span data-drag class="dirty">•</span></span></Show>
            <PatSelector />
            <MissingChip />
          </ChipBoundary>
        </div>
        <div class="tbc tbpanels">
          <ChipBoundary name={t('d.ui.pn.panels')}>
            <div class="tabs">
              <Tab on={!barBelow()} act={() => { leaveMixView(); A.playlistFront(); }} tip={t('a.tb.songTip')} name={t('a.tb.song')} label={t('a.tb.song')} />
              <Tab on={U.mixView || !U.mixMin} act={toggleMixer} tip={t('a.tb.mixerTip')} name={t('a.mn.mixer')} label={t('a.mn.mixer')} />
              <Tab on={!!U.rollWin} act={toggleRollShown} tip={t('a.tb.rollTip')} name={t('a.mn.roll')} label={t('a.tb.notes')} cls="rollbtn" />
              <Tab on={!!U.rackWin} act={toggleRackShown} tip={t('a.tb.rackTip')} name={t('a.mn.rack')} label={t('a.tb.steps')} />
              <Tab on={lensDock().open && !U.mixView} act={toggleLensDock} tip="Dock measured master waveform and spectrogram" name="Lens monitor" label="Lens" cls="lens-tab" />
              <Tab on={U.deviceDock && !U.mixView} act={toggleDeviceDock} tip={t('d.ws.devicesTip')} name={t('d.ws.devices')} label={t('d.ws.devices')} cls="device-tab" />
            </div>
          </ChipBoundary>
        </div>
        <div class="tbc tbout" data-drag>
          <CoveredPlay />
          <ChipBoundary name={t('d.ui.pn.panels')}>
            <UpdateChip />
            <GenerateChip />
            <Show when={wins()}>
              <button class={['tbtn icon winsbtn', { on: !anyTucked() }]} onClick={() => (anyTucked() ? A.showPlugs() : A.playlistFront())}
                title={anyTucked() ? t('a.tb.showWins', { n: wins() }) : t('a.tb.hideWins')} aria-label={t('a.tb.windows', { n: wins() })}>
                <PanelIcon name="windows" /><span class="cnt mono">{wins()}</span>
              </button>
            </Show>
            <Show when={midiStatus()?.selected}>
              <button class="ibtn midibtn" onClick={() => setU('settings', true)}
                title={midiStatus()?.connected ? t('a.tb.midiOn', { name: midiStatus()!.connected!.name }) : t('a.tb.midiOff')}>
                <span class={['midiled', { on: !!midiStatus()?.connected, hit: midiFlash() }]} />
                {/* what is played right now (a key, or the chord), else the MIDI tag: a fixed width, so the bar never shifts */}
                <span class="midinote" aria-live="off">
                  <Show when={heldLabel(midiHeld())} fallback={<span class="tag9">MIDI</span>}>{l => <>
                    <Show when={l().chord}><Icon d="M4 7h9 M4 12h9 M4 17h9 M17 4v15" size={11} /></Show>
                    <span class={['mono', { chord: l().chord }]} title={l().chord ? t('a.tb.midiChord') : undefined}>{l().text}</span>
                  </>}</Show>
                </span>
              </button>
            </Show>
            {/* turned off, the button keeps its room (an empty slot of its width) */}
            <button class="askbtn linksbtn" title={t('d.key.btnTip')} onClick={() => setU('midiMaps', true)}>
              <Icon d="M10 14a4 4 0 0 0 6 .5l3-3a4 4 0 0 0-6-6l-1.5 1.5 M14 10a4 4 0 0 0-6-.5l-3 3a4 4 0 0 0 6 6l1.5-1.5" size={13} sw={1.9} />
              <span>{t('d.key.btn')}</span>
            </button>
            <Show when={prefs().askButton} fallback={<AskSlot />}><AskButton /></Show>
            <button class="btn exportbtn" title={t('a.ex.title') + '\n' + t('u.export')} onClick={() => setU('exportOpen', true)}>{t('a.mn.exportSub')}</button>
          </ChipBoundary>
        </div>
      </div>
      <Show when={win}>
        <div class="winbtns">
          <button title={t('a.tb.minimize') + '\n' + t('u.minimize')} aria-label={t('a.tb.minimize')} onClick={() => void win!.minimize()}><svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 5h10" stroke="currentColor" /></svg></button>
          <Show when={isFullscreen()}>
            <button title={t('a.tb.exitFull')} aria-label={t('a.tb.exitFull')} onClick={() => void setFullscreen(false)}>
              <svg width="10" height="10" viewBox="0 0 10 10"><path d="M3.5 .5v3h-3 M6.5 .5v3h3 M3.5 9.5v-3h-3 M6.5 9.5v-3h3" fill="none" stroke="currentColor" /></svg>
            </button>
          </Show>
          <button hidden={isFullscreen()} title={(maxed() ? t('a.tb.restore') : t('a.tb.maximize')) + '\n' + t('u.maximize')} aria-label={maxed() ? t('a.tb.restore') : t('a.tb.maximize')} onClick={() => void win!.toggleMaximize()}>
            <Show when={maxed()} fallback={<svg width="10" height="10" viewBox="0 0 10 10"><rect x=".5" y=".5" width="9" height="9" fill="none" stroke="currentColor" /></svg>}>
              <svg width="10" height="10" viewBox="0 0 10 10"><path d="M2.5 2.5V.5h7v7h-2 M.5 2.5h7v7h-7z" fill="none" stroke="currentColor" /></svg>
            </Show>
          </button>
          <button class="close" title={t('a.tb.close') + '\n' + t('u.closeApp')} aria-label={t('a.tb.close')} onClick={() => void win!.close()}><svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 0l10 10M10 0L0 10" stroke="currentColor" stroke-width="1.1" /></svg></button>
        </div>
      </Show>
    </div>
  );
}

/**
 * The transport, between the song and the devices: what is selected and the status line on the left; the position,
 * play, stop and record, the tempo and the key in the middle; the recording switches, the volume and the master's
 * level on the right. Under the song on its own; under the whole stage while the Mix view or a full-size Piano roll
 * covers the song (`barBelow`), so it never goes away.
 */
/** While the computer's keys play notes: which note they start on, and what else they can do. */
function PianoStrip() {
  const straight = () => typingLayout() === 'straight';
  return (
    <div class="pianostrip" role="group" aria-label={t('a.tb.typMenu')}>
      <button class="smallbtn" title={t('b.tk.octDown')} onClick={() => shiftOctave(-1)}>−</button>
      <span class="mono">{(straight() ? 'A' : 'Z') + ' = ' + noteName(typingZ())}</span>
      <button class="smallbtn" title={t('b.tk.octUp')} onClick={() => shiftOctave(1)}>+</button>
      <button class={['smallbtn', { on: typingLayout() === 'scale' }]} aria-pressed={typingLayout() === 'scale' ? 'true' : 'false'} title={t('a.tb.typScaleTip')}
        onClick={() => setTypingLayout(typingLayout() === 'scale' ? 'straight' : 'scale')}>{t('b.tk.sw.scale')}</button>
      <button class={['smallbtn', { on: typingPedal() !== 'up' }]} aria-pressed={typingPedal() !== 'up' ? 'true' : 'false'} title={t('b.tk.pedalTip')} onClick={togglePedal}>{t('b.tk.pedal')} <kbd>Tab</kbd></button>
      <button class="smallbtn" title={t('b.tk.stopTip')} aria-label={t('b.tk.stopTip')} onClick={() => setTypingOn(false)}>×</button>
    </div>
  );
}
export function TransportBar() {
  let inEl!: HTMLDivElement, barEl!: HTMLDivElement, gridEl!: HTMLDivElement;
  fitBar(() => barEl, () => gridEl);
  let inHold = 0, lastInScale = -1, lastInBg = '';
  onMount(() => {
    const stop = addFrameTask(() => {
      if (!inEl) return;
      const next = Math.max(tele.frame.inLevel, inHold * 0.9);
      inHold = next < 1e-5 ? 0 : next;
      const scale = Math.round(Math.min(1, Math.sqrt(inHold)) * 1000) / 1000;
      if (scale !== lastInScale) {
        lastInScale = scale;
        inEl.style.transform = `scaleX(${scale})`;
      }
      const bg = inHold > 0.89 ? 'var(--red)' : inHold > 0.5 ? 'var(--amber)' : 'var(--green)';
      if (bg !== lastInBg) {
        lastInBg = bg;
        inEl.style.background = bg;
      }
    });
    onCleanup(stop);
  });
  const bpmDown = (e: PointerEvent) => {
    if (e.button !== 0) return; e.preventDefault();
    let g: Gesture | undefined;
    let v = S.project.bpm, lx = e.clientX, ly = e.clientY;
    track(ev => {
      const d = (ev.clientX - lx) + (ly - ev.clientY); lx = ev.clientX; ly = ev.clientY;
      if (!d) return;
      v = clamp(v + d * (ev.shiftKey ? 0.05 : 0.5), 20, 999);
      const b = clampBpm(ev.shiftKey ? v : Math.round(v));
      if (b !== S.project.bpm) (g ??= new Gesture('Tempo')).update([{ op: 'setBpm', bpm: b }]);
      say('Tempo ' + b.toFixed(2) + ' BPM');
    }, () => g?.end(), 'ns-resize');
  };
  const bpmWheel = (e: WheelEvent) => {
    const d = e.deltaY || e.deltaX; if (!d) return;
    e.preventDefault();
    const b = clampBpm(S.project.bpm + (d < 0 ? 1 : -1) * (e.shiftKey ? 0.01 : 1));
    wheelEdit('bpm', 'Tempo', [{ op: 'setBpm', bpm: b }]);
    say('Tempo ' + b.toFixed(2) + ' BPM');
  };
  // the readout shows the tempo AT THE PLAYHEAD when the map plays one (#292's "toolbar tempo
  // shows BPM-at-playhead when mapped"): a memo compiles the map reactively (Solid tracks the
  // elements' leaves, so the store's in-place state merges recompute it — an array-identity
  // cache would serve a stale tempo after an undo), and the frame task reads it per frame.
  // PAT mode plays one constant base tempo, so it keeps the base; the knob still edits the
  // base — and clears the map (a.tb.bpmTipMapped says so). The JSX fallback reads the base
  // reactively, so a broken project value fails this one cell (the boundary test bombs bpm).
  const mapped = () => !!S.project.tempoPoints?.length;
  const bpmTip = () => (mapped() ? t('a.tb.bpmTipMapped', { base: S.project.bpm.toFixed(2) }) : t('a.tb.bpmTip'));
  const compiled = createMemo(() => compiledTempo(S.project.tempoPoints));
  const [bpmShown, setBpmShown] = createSignal('');
  let lastBpmTxt = '';
  onMount(() => onCleanup(addFrameTask(() => {
    const pts = S.project.tempoPoints;
    const txt = !patMode() && pts?.length ? bpmAt(compiled(), S.project.bpm, curBeat()).toFixed(2) : S.project.bpm?.toFixed(2) ?? '';
    if (txt === lastBpmTxt) return;
    lastBpmTxt = txt;
    setBpmShown(txt);
  })));
  const [bpmEditing, setBpmEditing] = createSignal(false);
  let bpmField!: HTMLSpanElement;
  let bpmInput!: HTMLInputElement;
  const editBpm = () => {
    setBpmEditing(true);
    bpmInput.focus();
    bpmInput.select();
  };
  const finishBpm = (save: boolean, keyboard = false) => {
    if (!bpmEditing()) return;
    if (save) {
      const raw = bpmInput.value.trim();
      const bpm = /^\d+(?:[.,]\d{1,2})?$/.test(raw) ? Number(raw.replace(',', '.')) : NaN;
      if (bpm >= 20 && bpm <= 999) {
        if (bpm !== S.project.bpm) void commit([{ op: 'setBpm', bpm }], 'Tempo');
      } else if (keyboard) {
        bpmInput.setCustomValidity(t('a.tb.bpmInvalid'));
        bpmInput.reportValidity();
        return;
      } else {
        // clicked away from a tempo it cannot take: it closes, but says why nothing changed
        say(t('a.tb.bpmInvalid'));
      }
    }
    setBpmEditing(false);
    if (keyboard) bpmField.focus();
  };
  const [metroSound, setMetroSound] = createSignal<MetronomeSound>('classic');
  onMount(() => {
    void enqueue(() => be().metronomeSound()).then(setMetroSound).catch(() => {});
  });
  const metroMenu = (e: MouseEvent) => {
    e.preventDefault(); e.stopPropagation();
    openMenu(e.clientX, e.clientY, [
      { t: 'title', label: t('a.tb.metroSound') },
      ...METRONOME_SOUNDS.map(([sound, key]): MenuItem => ({
        t: 'item', label: t(key), checked: metroSound() === sound,
        act: () => void enqueue(() => be().metronomeSound(sound)).then(setMetroSound)
          .catch(error => notify(t('a.tb.metroSoundError', { error: String(error) }))),
      })),
    ]);
  };
  const tapper = new TapTracker();
  const [tapping, setTapping] = createSignal(false);
  let tapTimer = 0;
  onCleanup(() => clearTimeout(tapTimer));
  const doTap = (e?: MouseEvent) => {
    const r = tapper.tap(performance.now(), !e?.shiftKey);
    setTapping(true);
    clearTimeout(tapTimer);
    tapTimer = window.setTimeout(() => setTapping(false), 2000);
    if (r.bpm != null) {
      wheelEdit('tap-bpm', 'Tap tempo', [{ op: 'setBpm', bpm: r.bpm }], 2000);
      say(`Tap tempo · ${r.bpm.toFixed(2)} BPM (${r.count}×)`);
    } else {
      say(t('a.tb.tapKeep'));
    }
  };
  const recDest = () => {
    const pat = A.patRecords() ? curPat() : undefined;
    if (pat) return { label: pat.name, tip: t('d.rec.destPat', { name: pat.name }) };
    const dest = A.recTargetName(U.start);
    return { label: dest, tip: t('d.rec.dest', { what: A.recFilterName(), dest }) };
  };
  // where recorded audio comes from: the input, or the app's own output (the master, the selected mixer strip)
  const recSources = (): MenuItem[] => {
    const src = T().recSource, sel = U.mixSel, web = isWebDemo();
    const outs = [0, ...(S.project.inserts.some(m => m.id === sel && m.id !== 0) ? [sel] : [])];
    if (src > 0 && !outs.includes(src) && S.project.inserts.some(m => m.id === src)) outs.push(src);
    return [
      { t: 'title', label: t('a.tb.recFrom') },
      { t: 'item', label: t('a.tb.recInput'), title: t('a.tb.recAudioTip'), checked: src < 0, disabled: web, act: () => void A.setRecSource(-1) },
      ...outs.map((id): MenuItem => ({
        t: 'item', label: t('a.tb.recResample', { name: A.resampleName(id) }), title: t(web ? 'a.tb.recResampleWeb' : 'a.tb.recResampleTip'),
        checked: src === id, disabled: web, act: () => void A.setRecSource(id),
      })),
    ];
  };
  // FL: right-click on Record chooses what a recording captures
  const recMenu = (e: MouseEvent) => {
    e.preventDefault(); e.stopPropagation();
    openMenu(e.clientX, e.clientY, [
      { t: 'title', label: t('a.tb.recWhat') },
      { t: 'item', label: t('a.tb.recAudio'), title: t('a.tb.recAudioTip'), checked: T().recAudio, act: () => void A.setRecFilter('audio', !T().recAudio) },
      { t: 'item', label: t('a.tb.recNotes'), title: t(A.resampling() ? 'a.tb.recNotesResample' : 'a.tb.recNotesTip'), checked: T().recNotes && !A.resampling(), disabled: A.resampling(), act: () => void A.setRecFilter('notes', !T().recNotes) },
      { t: 'item', label: t('a.tb.recAutomation'), title: t('a.tb.recAutomationTip'), checked: T().recAutomation, act: () => void A.setRecAutomation(!T().recAutomation) },
      { t: 'item', label: t('a.tb.recAutoLatch'), title: t('a.tb.recAutoLatchTip'), disabled: !T().recAutomation, checked: T().recAutoLatch, act: () => void A.setRecAutoLatch(!T().recAutoLatch) },
      { t: 'sep' },
      ...recSources(),
      { t: 'sep' },
      { t: 'sub', label: t('a.tb.recQuantize'), items: A.REC_QUANTIZE.map(q => ({ t: 'item' as const, label: t(q.label), checked: T().recQuantize === q.beats, act: () => void A.setRecQuantize(q.beats) })) },
      { t: 'item', label: t('a.tb.recTyping'), kbd: 'Ctrl+T', title: t('a.tb.typOff'), checked: typingOn(), act: () => setTypingOn(!typingOn()) },
    ]);
  };
  // one click to an armed, tuned, heard microphone (state/vocalRec.ts)
  const vocalsMenu = (e: MouseEvent) => {
    e.preventDefault(); e.stopPropagation();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    openMenu(r.left, r.bottom + 4, vocalMenu());
  };
  // FL: right-click on the typing keyboard switch chooses its layout
  const typingMenu = (e: MouseEvent) => {
    e.preventDefault(); e.stopPropagation();
    openMenu(e.clientX, e.clientY, [
      { t: 'title', label: t('a.tb.typMenu') },
      { t: 'item', label: t('b.tk.sw.piano'), title: t('a.tb.typOff'), checked: typingLayout() === 'straight', act: () => setTypingLayout('straight') },
      { t: 'item', label: t('a.tb.typPiano'), title: t('a.tb.typPianoTip'), checked: typingLayout() === 'rows', act: () => setTypingLayout('rows') },
      { t: 'item', label: t('a.tb.typScale'), title: t('a.tb.typScaleTip'), checked: typingLayout() === 'scale', act: () => setTypingLayout('scale') },
      { t: 'sep' },
      { t: 'item', label: t('a.tb.recTyping'), kbd: 'Ctrl+T', checked: typingOn(), act: () => setTypingOn(!typingOn()) },
    ]);
  };
  const bpmMenu = (e: MouseEvent) => {
    e.preventDefault(); e.stopPropagation();
    const b = S.project.bpm;
    const setB = (nb: number, label = 'Tempo') => {
      const c = clampBpm(nb);
      commit([{ op: 'setBpm', bpm: c }], label);
      say('Tempo ' + c.toFixed(2) + ' BPM');
    };
    const hasAudio = S.project.clips.some(c => c.kind === 'audio');
    openMenu(e.clientX, e.clientY, [
      { t: 'title', label: 'Tempo · ' + b.toFixed(2) + ' BPM' + (mapped() ? ' · ' + t('a.tb.baseTag') : '') },
      { t: 'item', label: t('a.tb.bpmEnter'), act: editBpm },
      { t: 'item', label: t('a.tb.tapMenu'), kbd: t('a.tb.tapKbd'), act: () => doTap() },
      { t: 'item', label: t('a.tb.detectProj'), disabled: !hasAudio, act: () => A.openMusicAnalysis({}) },
      { t: 'sep' },
      { t: 'item', label: t('a.tb.halfTempo', { bpm: clampBpm(b / 2).toFixed(1) }), disabled: b / 2 < 20, act: () => setB(b / 2, t('a.tb.halfLabel')) },
      { t: 'item', label: t('a.tb.doubleTempo', { bpm: clampBpm(b * 2).toFixed(1) }), disabled: b * 2 > 999, act: () => setB(b * 2, t('a.tb.doubleLabel')) },
      { t: 'sep' },
      { t: 'chips', label: t('a.tb.quickPick'), options: ['80', '90', '100', '110', '120', '128', '140', '160'], active: [80, 90, 100, 110, 120, 128, 140, 160].indexOf(Math.round(b)), pick: i => setB([80, 90, 100, 110, 120, 128, 140, 160][i]) },
    ], 260);
  };
  const T = () => S.transport;
  // custom title bar: empty toolbar areas and the project name drag the window, 2× click maximises
  const picked = () => S.project.inserts.find(m => m.id === U.mixSel);
  return (
    <div ref={barEl} class="toolbar tband" data-testid="transport">
      <Show when={typingOn()}><PianoStrip /></Show>
      <Show when={stripShows()}><RecordStrip /></Show>
      <div ref={gridEl} class="tbgrid">
        <div class="tbc tbsel">
          <ChipBoundary name={t('d.ui.pn.transport')}>
            <Show when={picked()}>{m => <>
              <span class="selName ell">{insName(m())}</span>
              <button class="adddev" title={t('a.tb.addDeviceTip')} onClick={() => openFxPicker(m().id)}><Icon d="M12 5v14 M5 12h14" size={13} sw={1.8} /><span class="lbl">{t('a.tb.addDevice')}</span></button>
            </>}</Show>
          </ChipBoundary>
          {/* the status line (FL's hint bar): the Browser's preview while it plays, else what the last action did and what the tool does */}
        <div class="tbc tbstatus">
          <ChipBoundary name={t('d.ui.pn.menus')}>
            <span class="hled" style={{ background: S.transport.rec && U.playing ? 'var(--red)' : U.playing ? 'var(--accent)' : 'var(--fg6)' }} />
            <Show when={shownPreview()} fallback={<>
              <span class="readout" data-readout title={U.readout}><DemoMessage text={U.readout} /></span>
            </>}>
              <PreviewLine />
            </Show>
            <Show when={U.alt}><span class="offgrid">OFF GRID</span></Show>
            {/* Record armed: where the recording goes (the first free track, a new one, the looping pattern) */}
            <Show when={T().rec && !S.project.tracks.some(x => x.arm)}>
              <span class="recdest" title={recDest().tip}>● {recDest().label}</span>
            </Show>
            <div class="row inrow" title={t('a.tb.inLevel')} style={{ gap: '6px', display: T().rec || T().monitor ? 'flex' : 'none' }}>
              <span class="tag9">IN</span>
              <div class="inmeter"><div ref={inEl} /></div>
            </div>
          </ChipBoundary>
        </div>
        </div>
        <div class="tpill">
          <ChipBoundary name={t('d.ui.pn.transport')}>
            <div class="seg patsong" title={t('a.tb.patSongTip')}>
              <button class={['pat', { on: patMode() }]} onClick={() => A.switchMode(true)}>Pat</button>
              <button class={['song', { on: !patMode() }]} onClick={() => A.switchMode(false)}>Song</button>
            </div>
            <div class="pval tbtime"><PosReadout /><span class="pvlab">{t(prefs().clockTime ? 'a.tb.lblTime' : 'a.tb.lblBar')}</span></div>
            <div class="seg tport">
              <button title={patMode() ? t('a.tb.playPat') : t('a.tb.playSong')} data-act="play" class={{ play: U.playing || U.patPlaying }} onClick={() => void A.togglePlay()}>
                <svg width="11" height="11" viewBox="0 0 14 14"><path d="M3 1.5v11l9-5.5z" fill="currentColor" /></svg>
              </button>
              <button title={t('a.tb.stopTip')} onClick={() => void A.stop(!(U.playing || U.patPlaying))}><svg width="10" height="10" viewBox="0 0 12 12"><rect x="1" y="1" width="10" height="10" rx="1" fill="currentColor" /></svg></button>
              <button title={t('a.tb.recTip', { what: A.recFilterName() })} class={['rec', { armed: T().rec }]} onClick={A.toggleRec} onContextMenu={recMenu}>
                <svg width="10" height="10" viewBox="0 0 12 12"><circle cx="6" cy="6" r="5" fill="currentColor" /></svg>
              </button>
            </div>
            <div class="tbtempo pval">
              <ChipBoundary name={t('d.ui.pn.transport')}>
            <div class="clockbox" onContextMenu={bpmMenu}>
              <Show when={bpmEditing()} fallback={
                <span ref={bpmField} class="bpm" role="button" tabindex={0} title={bpmTip()}
                  onPointerDown={bpmDown} onWheel={bpmWheel} onDblClick={editBpm}
                  onKeyDown={e => {
                    if (e.key !== 'Enter' && e.key !== ' ') return;
                    e.preventDefault(); e.stopPropagation(); editBpm();
                  }}>{bpmShown() || S.project.bpm.toFixed(2)}</span>
              }>
                <input title={t('u.bpm')} ref={bpmInput} class="bpm bpm-input" type="text" inputmode="decimal" aria-label="BPM"
                  value={S.project.bpm.toFixed(2)} onInput={e => e.currentTarget.setCustomValidity('')}
                  onBlur={() => finishBpm(true)} onContextMenu={e => e.stopPropagation()}
                  onKeyDown={e => {
                    e.stopPropagation();
                    if (e.key === 'Enter' || e.key === 'Escape') {
                      e.preventDefault(); finishBpm(e.key === 'Enter', true);
                    }
                  }} />
              </Show>
              <span class="tag9">BPM</span>
              <button class={['tapbtn', { on: tapping() }]} data-tap title={t('a.tb.tapTip')} onClick={e => doTap(e)}>TAP</button>
            </div>
              <span class="pvlab">{t('a.tb.lblTempo')}</span>
              </ChipBoundary>
            </div>
            <div class="pval pkey"><ChipBoundary name={t('d.ui.pn.transport')}><KeyBadge /><span class="pvlab">{t('a.tb.lblKey')}</span></ChipBoundary></div>
            <SongPos />
          </ChipBoundary>
        </div>
        <div class="tbc tbright">
          <ChipBoundary name={t('d.ui.pn.transport')}>
            <Show when={S.project.loop}>{l => (
              <span data-drag class="loopText" title={t('a.tb.loopTip')}
                onContextMenu={e => { e.preventDefault(); openMenu(e.clientX, e.clientY, [{ t: 'item', label: t('a.pl.deleteLoop'), act: () => { A.setLoop(null, t('a.pl.deleteLoop')); say(t('a.pl.loopDeleted')); } }]); }}>
                LOOP {fmtPos(l().a, sigs())} – {fmtPos(l().b, sigs())}
              </span>
            )}</Show>
            <div class="tbtoggles">
            <button title={t('d.vrec.btn')} aria-label={t('d.vrec.title')} class="tsw vrecbtn" onClick={vocalsMenu} onContextMenu={vocalsMenu}>
              <Icon d="M12 3q3 0 3 3v5q0 3-3 3t-3-3V6q0-3 3-3Z M6 11a6 6 0 0 0 12 0 M12 17v4 M9 21h6" size={13} sw={1.9} />
            </button>
            <button title={t('a.tb.monTip') + '\n' + t('u.monitor')} class={['tsw monbtn', { on: T().monitor }]} aria-pressed={T().monitor ? 'true' : 'false'} onClick={A.toggleMonitor}>
              <Icon d="M3 16v-4a9 9 0 0 1 18 0v4 M3 14h3q2 0 2 2v3q0 2-2 2H5q-2 0-2-2z M21 14h-3q-2 0-2 2v3q0 2 2 2h1q2 0 2-2z" size={13} sw={1.9} />
            </button>
            <button title={t('a.tb.metroTip')} class={['tsw metrobtn', { on: T().metro }]} aria-pressed={T().metro ? 'true' : 'false'} onClick={() => void A.setTransportFlag('metro', !T().metro)} onContextMenu={metroMenu}>
              <Icon d="M16 7l-1-4H9L4 21h16l-2-8 M11 17l9-13 M6 16h12" size={13} sw={1.9} />
            </button>
            <button class={['tsw count', { on: T().countIn }]} aria-pressed={T().countIn ? 'true' : 'false'} title={t('a.tb.countTip')} onClick={() => void A.setTransportFlag('countIn', !T().countIn)}>1 bar</button>
            {/* an input mode, like record and monitor: with the transport's switches */}
            <button class={['tsw typkb', { on: typingOn() }]} aria-pressed={typingOn() ? 'true' : 'false'} title={!typingOn() ? t('a.tb.typOff') : typingLayout() === 'scale' ? t('a.tb.typOnScale', { scale: scaleText(), z: noteName(typingZ()), q: noteName(typingQ()) }) : typingLayout() === 'straight' ? t('b.tk.onStraight', { a: noteName(typingBase()) }) : t('a.tb.typOn', { z: noteName(typingBase()), q: noteName(typingBase() + 12) })}
              onClick={() => setTypingOn(!typingOn())} onContextMenu={typingMenu}>
              <Icon d="M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2Z M7 5v8 M12 5v8 M17 5v8" size={13} sw={1.9} />
              <span class="lbl">{t('a.tb.typLabel')}</span>
            </button>
            <button class="tsw" title="Arm and capture the last MIDI phrase while stopped (up to 30 seconds; a new phrase starts after 4 seconds of silence)" onClick={e => openMenu(e.clientX, e.clientY, [
              { t: 'item', label: 'Arm MIDI capture for selected instrument', act: () => void armMidiCapture() },
              { t: 'item', label: 'Capture MIDI as new pattern', act: () => void captureMidi() },
              { t: 'item', label: 'Clear and disarm MIDI capture', act: () => void clearMidiCapture() },
            ])}>Capture MIDI</button>
            <button class={['tsw follow', { on: U.follow }]} aria-pressed={U.follow ? 'true' : 'false'} title={t('a.tb.followTip')} onClick={() => setU('follow', !U.follow)}>
              <Icon d="M5 4v16 M9 8l10 4-10 4z" size={12} />
              <span class="lbl">{t('a.tb.follow')}</span>
            </button>
            </div>
            <MainVolume />
            <MasterOut />
            <Show when={prefs().cpuMeter}><CpuMeter /></Show>
          </ChipBoundary>
        </div>
      </div>
    </div>
  );
}

/**
 * The application menus. A press opens one under its title; while one is open, pressing or
 * moving over another title switches to it in one step (dismissal of presses elsewhere is
 * handled at the document level — see ContextMenu — so nothing covers the bar).
 */
function MenuBar() {
  const [open, setOpen] = createSignal(-1);
  effect(() => { if (!U.menu) setOpen(-1); });
  const win = be().win;
  const none = () => !U.sel.length;
  const wins = () => U.plugs.length + (rackFloating() ? 1 : 0) + (rollFloating() ? 1 : 0);
  onMount(() => void refreshRecent());
  /** File → Open recent: newest first, the open project ticked, a moved or deleted file shown but not openable. */
  const recentItems = (): MenuItem[] => {
    const list = recent();
    const sketchItems: MenuItem[] = drafts().map(d => {
      const date = new Date(d.savedMs).toLocaleString(lang(), { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' });
      const details = d.details ? ' · ' + t('a.mn.draftDetails', { bpm: d.details.bpm, n: d.details.tracks }) : '';
      return { t: 'item', label: date + details, disabled: U.openingProject, act: () => void A.projectOpen(undefined, d.id) };
    });
    if (sketchItems.length) sketchItems.unshift({ t: 'sec', label: t('a.mn.drafts') });
    if (!list.length && sketchItems.length) return sketchItems;
    if (!list.length) return [{ t: 'item', label: t('a.mn.recentNone'), disabled: true, act: () => {} }];
    const labels = recentLabels(list);
    const items: MenuItem[] = list.map((r, i) => r.exists
      ? { t: 'item', label: labels[i], title: r.path, checked: samePath(r.path, S.path), disabled: U.openingProject, act: () => void A.projectOpen(r.path) }
      : { t: 'item', label: t('a.mn.recentMissing', { name: labels[i] }), title: t('a.mn.recentMissingTip', { path: r.path }), disabled: true, act: () => {} });
    items.push({ t: 'sep' });
    if (list.some(r => !r.exists)) {
      items.push({ t: 'item', label: t('a.mn.recentPrune'), act: () => { void (async () => { for (const r of list.filter(x => !x.exists)) await forgetRecent(r.path); })(); } });
    }
    items.push({ t: 'item', label: t('a.mn.recentClear'), act: () => void forgetRecent() });
    if (sketchItems.length) items.push({ t: 'sep' }, ...sketchItems);
    return items;
  };
  /** Edit › Markers: add at the song position, jump, and every marker of the song (the palette finds them by name). */
  const markerItems = (): MenuItem[] => {
    const ms = MK.markers(), none = !ms.length;
    const items: MenuItem[] = [
      { t: 'item', label: t('a.mk.add'), kbd: 'Alt+T', title: t('a.mk.addTip'), act: () => void MK.addMarker() },
      { t: 'item', label: t('a.mk.prev'), kbd: 'Alt+←', disabled: none, act: () => MK.jump(-1) },
      { t: 'item', label: t('a.mk.next'), kbd: 'Alt+→', disabled: none, act: () => MK.jump(1) },
    ];
    if (none) return items;
    items.push({ t: 'sec', label: t('a.mk.inSong', { n: ms.length }) });
    for (const m of ms) items.push({ t: 'item', label: (m.name || t('a.mk.unnamed')) + ' · ' + fmtPos(m.at, sigs()), title: t('a.mk.jumpTip'), act: () => MK.jumpTo(m.id) });
    return items;
  };
  const menus: [TranslationKey, () => MenuItem[]][] = [
    ['a.mn.file', () => [
      { t: 'item', label: t('a.mn.new'), glyph: G.new, kbd: 'Ctrl+Shift+N', disabled: U.openingProject, act: () => void A.projectNew() },
      { t: 'item', label: t('a.mn.newProject'), glyph: G.new, title: t('a.mn.newProjectTip'), disabled: U.openingProject, act: () => openNewProject() },
      { t: 'item', label: t('a.mn.open'), glyph: G.open, kbd: 'Ctrl+O', disabled: U.openingProject, act: () => void A.projectOpen() },
      { t: 'sub', label: t('a.mn.openRecent'), glyph: G.open, items: [
        ...recentItems(),
        { t: 'sep' },
        { t: 'sec', label: t('a.mn.demo') },
        { t: 'item', label: 'Night Tram', title: t('a.mn.openDemoTip'), disabled: U.openingProject, act: () => void A.projectNew(true) },
        { t: 'item', label: 'OBSIDIAN 2093', title: t('a.mn.openDemoTip'), disabled: U.openingProject, act: () => void A.projectNew('obsidian') },
      ] },
      { t: 'sep' },
      { t: 'item', label: t('a.mn.save'), glyph: G.save, kbd: 'Ctrl+S', act: () => void A.projectSave(false) },
      { t: 'item', label: t('a.mn.saveAs'), glyph: G.saveAs, kbd: 'Ctrl+Shift+S', act: () => void A.projectSave(true) },
      { t: 'item', label: t('a.mn.saveVersion'), glyph: G.saveAs, kbd: 'Ctrl+N', title: t('a.mn.saveVersionTip'), act: () => void A.projectSave(false, true) },
      { t: 'item', label: t('a.mn.saveTemplate'), glyph: G.saveAs, title: t('a.mn.saveTemplateTip'), act: () => {
        // the name prompt opens just below the menu bar (the menu itself is gone by now)
        const suggested = S.path ? baseName(S.path).replace(/\.(stinstudio|synkopa|wave)$/i, '') : '';
        openRename(24, 40, suggested, v => void A.templateSave(v), t('a.mn.saveTemplate'));
      } },
      // Styles (styles.md): your sound as one named thing, saved, applied, blended, drafted from a reference
      { t: 'sub', label: t('st.mn.sub'), glyph: G.saveAs, items: [
        { t: 'item', label: t('st.mn.newSong'), title: t('st.newTip'), disabled: U.openingProject, act: () => openStyles('browse') },
        { t: 'item', label: t('st.mn.save'), title: t('st.saveNote'), act: () => openStyles('save') },
        { t: 'item', label: t('st.mn.restyle'), title: t('st.mn.restyleTip'), act: () => openStyles(S.project.stin?.style ? 'restyle' : 'browse', S.project.stin?.style?.name) },
        { t: 'item', label: t('st.mn.fromRef'), title: t('st.refTip'), act: () => void styleFromReference() },
        { t: 'sep' },
        { t: 'item', label: t('st.mn.browser'), act: () => openStyles('browse') },
      ] },
      { t: 'sep' },
      // FL-style: what comes in and what goes out each sit behind one row
      { t: 'sub', label: t('a.mn.importSub'), glyph: G.midiImport, items: [
        { t: 'item', label: t('d.map.menuFile'), title: t('d.map.tip'), act: mapSong },
        { t: 'item', label: t('a.mn.iMidi'), act: () => void A.midiImport() },
        { t: 'item', label: t('a.mn.iXml'), act: () => void A.musicxmlImport() },
      ] },
      { t: 'sub', label: t('a.mn.exportSub'), glyph: G.export, items: [
        { t: 'item', label: t('a.mn.xAudio'), kbd: 'Ctrl+Shift+R', act: () => setU('exportOpen', true) },
        { t: 'item', label: t('a.mn.xVideo'), title: t('a.mn.exportVideoTip'), act: () => setU('videoExportOpen', true) },
        { t: 'item', label: t('a.mn.xMidi'), disabled: !S.project.clips.some(c => c.kind === 'pat' && !c.muted), act: () => void A.midiExport() },
        { t: 'item', label: t('a.mn.xZip'), disabled: U.projectZipBusy || U.openingProject, act: () => void A.projectExportZip() },
        { t: 'sep' },
        { t: 'item', label: t('a.mn.xInPlace'), kbd: 'Ctrl+Alt+E', title: t('a.pl.inPlaceTip'), disabled: !S.project.clips.some(c => U.sel.includes(c.id) && c.kind !== 'auto') && !S.project.loop, act: () => void A.exportInPlace() },
        { t: 'item', label: t('a.mn.xRange'), title: S.project.loop ? t('a.pl.inPlaceRangeTip') : t('d.act.inPlaceNoRange'), disabled: !A.rangeInPlaceClips().length, act: () => void A.exportRangeInPlace() },
      ] },
      { t: 'item', label: t('a.mn.projectInfo'), glyph: G.info, title: t('a.mn.projectInfoTip'), act: () => openProjectInfo() },
      { t: 'sep' },
      { t: 'item', label: t('a.mn.midiMaps'), glyph: G.midiMaps, kbd: 'Ctrl+Alt+M', title: t('a.mn.midiMapsTip'), act: () => setU('midiMaps', true) },
      { t: 'item', label: t('a.mn.settings'), glyph: G.settings, act: () => setU('settings', true) },
      ...(win ? [{ t: 'sep' } as MenuItem, { t: 'item', label: t('a.mn.exit'), glyph: G.exit, kbd: 'Alt+F4', act: () => void win.close() } as MenuItem] : []),
    ]],
    ['a.mn.edit', () => [
      { t: 'item', label: S.undoLabel ? `${t('a.mn.undo')}: ${S.undoLabel}` : t('a.mn.undo'), glyph: G.undo, kbd: 'Ctrl+Z', disabled: !S.canUndo, act: () => void A.undo() },
      { t: 'item', label: S.redoLabel ? `${t('a.mn.redo')}: ${S.redoLabel}` : t('a.mn.redo'), glyph: G.redo, kbd: 'Ctrl+Shift+Z', disabled: !S.canRedo, act: () => void A.redo() },
      { t: 'sep' },
      { t: 'item', label: t('a.mn.cut'), glyph: G.cut, kbd: 'Ctrl+X', disabled: none(), act: A.cut },
      { t: 'item', label: t('a.mn.copy'), glyph: G.copy, kbd: 'Ctrl+C', disabled: none(), act: A.copy },
      { t: 'item', label: t('a.mn.paste'), glyph: G.paste, kbd: 'Ctrl+V', disabled: !A.hasClipboard(), act: () => A.paste() },
      { t: 'item', label: t('a.mn.dup'), glyph: G.dup, kbd: 'Ctrl+B', disabled: none(), act: A.duplicate },
      { t: 'item', label: t('a.pl.merge'), kbd: 'Ctrl+G', disabled: A.selPatClipCount() < 2, title: A.selPatClipCount() < 2 ? t('a.pl.mergeNeedTwo') : t('a.pl.mergeTip'), act: A.mergePatternClips },
      { t: 'item', label: t('a.mn.del'), glyph: G.del, kbd: 'Del', disabled: none(), act: () => A.delIds([...U.sel]) },
      { t: 'sep' },
      { t: 'item', label: t('a.mn.selAll'), glyph: G.selAll, kbd: 'Ctrl+A', disabled: !S.project.clips.length, act: A.selectAll },
      { t: 'sep' },
      { t: 'item', label: t('a.pl.smartTracks'), title: t('a.pl.smartTracksTip'), act: () => A.smartOrganizeTracks() },
      { t: 'sub', label: t('a.mk.menu'), items: markerItems() },
    ]],
    ['a.mn.view', () => [
      { t: 'sub', label: t('d.ws.workspace'), items: [
        ...PROFILES.map(p => ({ t: 'item' as const, label: profileName(p), checked: U.workspaceProfile === p, title: t('d.ws.profileTip'), act: () => switchWorkspace(p) })),
        { t: 'sep' }, { t: 'item', label: t('d.ws.reset'), title: t('d.ws.resetTip'), act: () => switchWorkspace(U.workspaceProfile, true) },
      ] },
      { t: 'item', label: 'Lens monitor', title: 'Dock measured master waveform and spectrogram', checked: lensDock().open && !U.mixView, act: toggleLensDock },
      { t: 'item', label: t('d.ws.devices'), title: t('d.ws.devicesTip'), checked: U.deviceDock && !U.mixView, act: toggleDeviceDock },
      { t: 'item', label: t('a.mn.browser'), glyph: panels.browser, kbd: 'Alt+F8', checked: U.pickOpen, act: () => setU('pickOpen', !U.pickOpen) },
      { t: 'item', label: t('a.mn.mixer'), glyph: panels.mixer, kbd: 'F9', checked: !U.mixMin, act: toggleMixer },
      { t: 'item', label: t('a.mn.mixMax'), checked: U.mixView, title: t('a.mn.mixMaxTip'), act: toggleMixView },
      { t: 'item', label: t('d.ses.view'), kbd: 'Tab', checked: U.sessionView, title: t('d.ses.viewTip'), act: toggleSessionView },
      { t: 'item', label: t('d.live.title'), title: t('d.live.tip'), act: openLive },
      { t: 'item', label: t('d.vis.title'), title: t('d.vis.tip'), act: openVisuals },
      { t: 'item', label: t('a.mn.rack'), glyph: panels.rack, kbd: 'F6', checked: !!U.rackWin, act: toggleRackShown },
      { t: 'item', label: t('a.mn.roll'), glyph: panels.roll, kbd: 'F7', checked: !!U.rollWin, act: toggleRollShown },
      { t: 'sub', label: t('a.mn.layout'), glyph: panels.windows, items: [
        { t: 'sec', label: t('a.mn.rack') }, ...dockMenu('rack'),
        { t: 'sec', label: t('a.mn.roll') }, ...dockMenu('roll'),
        { t: 'sec', label: t('a.mn.mixer') }, ...dockMenu('mix'),
        { t: 'sep' },
        { t: 'item', label: t('a.mn.layoutReset'), title: t('a.mn.layoutResetTip'), act: resetLayout },
      ] },
      { t: 'item', label: t(anyTucked() ? 'a.mn.winsShow' : 'a.mn.winsHide'), glyph: panels.windows, kbd: 'F5', disabled: !wins(), act: () => (anyTucked() ? A.showPlugs() : A.playlistFront()) },
      { t: 'item', label: t('d.neb.menu'), glyph: G.findSound, kbd: 'Ctrl+Shift+F', title: t('d.neb.menuTip'), act: () => void openNebula() },
      { t: 'item', label: t('d.dig.menu'), glyph: G.findSound, title: t('d.dig.menuTip'), act: () => void openDig() },
      { t: 'sep' },
      // the transport toggles the toolbar hides first on a narrow window
      { t: 'item', label: t('a.mn.metro'), kbd: 'Ctrl+M', checked: S.transport.metro, act: () => void A.setTransportFlag('metro', !S.transport.metro) },
      { t: 'item', label: t('a.mn.countIn'), checked: S.transport.countIn, act: () => void A.setTransportFlag('countIn', !S.transport.countIn) },
      { t: 'item', label: 'Studio engineer (PTT)', paletteLabel: 'Studio engineer · Push to talk (PTT) · Voice assistant · Ask AI', act: () => openStudioAssistant() },
      { t: 'sub', label: t('d.vrec.title'), items: vocalMenu().slice(1) },
      { t: 'sub', label: t('d.punch.menu'), items: [
        { t: 'item', label: t('d.punch.btn'), kbd: 'Shift+R', title: t('d.punch.tip'), act: () => void punchIn() },
        { t: 'item', label: t('d.punch.again'), kbd: 'Shift+E', act: () => void redoLast() },
        { t: 'item', label: t('d.redo.hear'), kbd: 'Shift+H', act: () => void hearLast() },
        { t: 'item', label: t('d.stk.double'), kbd: 'Shift+D', title: t('d.stk.doubleTip'), act: () => void stackVocal('double') },
        { t: 'item', label: t('d.stk.adlib'), kbd: 'Shift+A', title: t('d.stk.adlibTip'), act: () => void stackVocal('adlib') },
        { t: 'item', label: t('d.eng.btn'), kbd: 'Shift+N', title: t('d.eng.tip'), act: () => void engineer() },
      ] },
      { t: 'item', label: t('a.mn.monitor'), checked: S.transport.monitor, act: A.toggleMonitor },
      { t: 'item', label: t('a.mn.typing'), checked: typingOn(), act: () => setTypingOn(!typingOn()) },
      { t: 'item', label: 'Arm MIDI capture for selected instrument', act: () => void armMidiCapture() },
      { t: 'item', label: 'Capture MIDI as new pattern', act: () => void captureMidi() },
      { t: 'item', label: 'Clear and disarm MIDI capture', act: () => void clearMidiCapture() },

      { t: 'sep' },
      { t: 'item', label: t('a.mn.follow'), kbd: 'F', checked: U.follow, act: () => setU('follow', !U.follow) },
      tempoLaneMenuItem(),
      { t: 'item', label: t('a.mn.zoomIn'), glyph: G.zoomIn, kbd: 'Ctrl+=', act: () => A.zoomAt(1.25) },
      { t: 'item', label: t('a.mn.zoomOut'), glyph: G.zoomOut, kbd: 'Ctrl+−', act: () => A.zoomAt(0.8) },
      { t: 'sep' },
      { t: 'item', label: t('a.mn.fullscreen'), kbd: 'F11', checked: isFullscreen(), act: () => void toggleFullscreen() },
      // the whole interface's zoom, with its value in view: the same setting as Settings → Look
      { t: 'sub', label: t('a.mn.uiScale', { pct: Math.round(prefs().uiScale * 100) }), items: UI_SCALES.map(z => ({
        t: 'item' as const, label: Math.round(z * 100) + '%', checked: prefs().uiScale === z, act: () => setPref('uiScale', z),
      })) },
    ]],
    ['a.mn.help', () => [
      { t: 'item', label: t('a.mn.docs'), glyph: G.docs, act: () => void be().openDocs().catch(e => notify(t('a.mn.docsFailed', { error: String(e) }))) },
      { t: 'item', label: 'Studio engineer', glyph: G.ask, kbd: 'F1', act: () => openStudioAssistant() },
      { t: 'item', label: 'Open external AI (optional)', glyph: G.ask, act: () => askAI() },
      { t: 'item', label: t('a.cmd.title'), glyph: G.shortcuts, kbd: 'Ctrl+K', act: () => setPaletteOpen(true) },
      { t: 'item', label: t('a.mn.shortcuts'), glyph: G.shortcuts, kbd: '?', act: () => setU('help', true) },
      { t: 'sep' },
      { t: 'item', label: t('g.menu'), glyph: G.whatsNew, act: () => openGuide() },
      { t: 'item', label: featureTourLabel(), glyph: G.docs, act: openFeatureTour },
      { t: 'item', label: t('a.mn.updates'), glyph: G.updates, act: () => void checkUpdates() },
      { t: 'item', label: t('a.mn.whatsNew'), glyph: G.whatsNew, act: () => void showWhatsNew() },
      { t: 'sep' },
      { t: 'item', label: t('a.mn.about'), glyph: G.about, act: () => openAbout() },
    ]],
  ];
  setCommandMenus(menus);
  // whether the open menu was opened by a press on its own title (vs a hover switch): a press
  // on the open title toggles closed only then — a press on a hover-switched title keeps it,
  // so "click Edit while File is open" ends with Edit's menu open either way
  let byPress = false;
  const show = (i: number, el: HTMLElement) => {
    const r = el.getBoundingClientRect();
    closeMenu(); // remount: an open panel keeps the position it was mounted at
    openMenu(r.left, r.bottom + 3, menus[i][1](), 340);
    setOpen(i);
  };
  return (
    <div class={['menubar', { open: open() >= 0 }]} role="menubar">
      <For each={menus}>
        {([key], i) => (
          <button title={t('u.menu')} class={['mbtn', { on: open() === i() }]} role="menuitem" aria-haspopup="menu" aria-expanded={open() === i() ? 'true' : 'false'}
            onPointerDown={e => { if (e.button !== 0) return; e.preventDefault(); if (open() === i()) { if (byPress) closeMenu(); } else { byPress = true; show(i(), e.currentTarget); } }}
            onPointerEnter={e => { if (open() >= 0 && open() !== i()) { byPress = false; show(i(), e.currentTarget); } }}>{t(key)}</button>
        )}
      </For>
    </div>
  );
}

/**
 * FL's pattern selector: the current pattern (number, colour, name). Click = the patterns menu
 * (pick, new, clone, rename, split, delete); wheel = previous / next; + = new pattern.
 */
function PatSelector() {
  const n = () => { const p = curPat(); return p ? S.project.patterns.indexOf(p) + 1 : 0; };
  let acc = 0;
  const wheel = (e: WheelEvent) => {
    e.preventDefault();
    acc += e.deltaY || e.deltaX;
    if (Math.abs(acc) < 40) return;
    scrollPattern(acc > 0 ? 1 : -1); acc = 0;
  };
  return (
    <div class="patselbox" data-patsel>
      {/* the name shows the pattern in the Channel Rack; the arrow (or a right-click) lists the patterns */}
      <button class="patselbtn" title={t('b.ps.title')} onWheel={wheel} onClick={() => openRack()}
        onContextMenu={e => { e.preventDefault(); const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); patternMenu(r.left, r.bottom + 4, true); }}>
        <Show when={curPat()} fallback={<span class="ell" style={{ color: 'var(--fg5)' }}>—</span>}>
          {p => <>
            <span class="num mono">{n()}</span>
            <span class="sw" style={{ background: skin(p().color) }} />
            <span class="ell">{p().name}</span>
          </>}
        </Show>
      </button>
      <button class="patselarrow" title={t('b.ps.list')} aria-label={t('b.ps.list')}
        onClick={e => { const r = (e.currentTarget.previousElementSibling as HTMLElement).getBoundingClientRect(); patternMenu(r.left, r.bottom + 4, true); }}>
        <svg width="8" height="8" viewBox="0 0 8 8"><path d="M1 2.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.3" /></svg>
      </button>
      <button class="patselnew" title={t('b.pat.new') + '\n' + t('u.newPattern')} onClick={() => { newPattern(); openRack(); }}><Icon d="M12 5v14 M5 12h14" size={11} /></button>
    </div>
  );
}

/**
 * One alternative of a shortcut. A key combination ("Shift+Ctrl+L", "Ctrl + wheel") is drawn as key caps;
 * a gesture described in words ("double-click an audio clip") stays plain text: a cap around a sentence reads as a button.
 */
function KeyCombo(props: { k: string }) {
  // "Num + −" names two numpad keys, plus and minus: its "+" is a key, not a joiner
  const parts = () => (props.k.startsWith('Num ') ? [props.k] : props.k.split('+').map(x => x.trim()).filter(Boolean));
  const keys = () => parts().length > 0 && parts().every(x => x.length <= 9);
  return (
    <Show when={keys()} fallback={<span class="gesture">{props.k}</span>}>
      <span class="combo"><For each={parts()}>{x => <kbd>{x}</kbd>}</For></span>
    </Show>
  );
}

// Walkthrough actions reveal actual views only; no project mutation, recording or playback.
function launchTour(destination: TourDestination) {
  switch (destination) {
    case 'song': leaveMixView(); if (U.sessionView) toggleSessionView(); A.playlistFront(); break;
    case 'audio': openAudioSettings(); break;
    case 'browser': leaveMixView(); setU('pickOpen', true); break;
    case 'stash': void openNebula(); break;
    case 'dig': void openDig(); break;
    case 'rack': leaveMixView(); openRack(); break;
    case 'roll': openRoll(); break;
    case 'devices': leaveMixView(); if (!U.deviceDock) toggleDeviceDock(); break;
    case 'vocal': openVocal(); break;
    case 'mixer': showMixer(); break;
    case 'session': leaveMixView(); if (!U.sessionView) toggleSessionView(); break;
    case 'live': openLive(); break;
    case 'midi': setU('midiMaps', true); break;
    case 'visuals': openVisuals(); break;
    case 'export': setU('exportOpen', true); break;
    case 'settings': setU('settings', true); break;
    case 'palette': setPaletteOpen(true); break;
    case 'ask': openStudioAssistant(); break;
  }
}

export function Help() {
  // the list is for reading; finding a command by a word is the command palette's job (Ctrl+K), linked from the title
  const close = () => setU('help', false);
  return (
    <>
    <FeatureTour canLaunch={() => !guideState.open && !isMobile()} launch={launchTour} />
    <Show when={U.help}>
      <DialogBoundary name={t('a.tb.helpTitle')} close={close}>
      <div class="overlay" onPointerDown={close}>
        <div class="dialog helpdlg" aria-label={t('a.tb.helpTitle')} ref={el => modal(el, { close })} onPointerDown={e => e.stopPropagation()}>
          <div class="hd"><span>{t('a.tb.helpTitle')}</span>
            <button title={t('u.commands')} class="chip helpcmd" onClick={() => { close(); setPaletteOpen(true); }}>{t('a.cmd.title')}<kbd>Ctrl K</kbd></button>
            <button title={featureTourLabel()} class="smallbtn" onClick={() => { close(); openFeatureTour(); }}>{featureTourLabel()}</button>
            <button title={t('u.close')} aria-label={t('a.tb.close')} onClick={close}>×</button></div>
          <div class="helplist">
            <For each={shortcuts()}>
              {([a, k]) => <div class="sc"><span class="a">{a}</span><span class="k">{k.split(' · ').map(x => <KeyCombo k={x} />)}</span></div>}
            </For>
          </div>
        </div>
      </div>
      </DialogBoundary>
    </Show>
    </>
  );
}

/** Meter position (0..1) of a linear peak: −60 … +6 dBFS, the mixer meters' scale. */
const meterPos = (v: number) => clamp(((v > 1e-5 ? 20 * Math.log10(v) : -90) + 60) / 66, 0, 1);
/** Where 0 dBFS sits on that scale. */
const FULL_POS = meterPos(1);

/** The master's output level (FL Studio's toolbar peak meter) and its clip latch: red with how far
 *  over 0 dBFS the mix went, until clicked, because an export clips exactly there. */
function MasterOut() {
  let l!: HTMLDivElement, r!: HTMLDivElement;
  let hl = -1, hr = -1;
  onMount(() => onCleanup(addFrameTask(() => {
    const e = tele.frame.ins.get(0);
    const nl = Math.max(e?.l ?? 0, hl * 0.9), nr = Math.max(e?.r ?? 0, hr * 0.9);
    if (nl === hl && nr === hr) return;
    hl = nl < 1e-5 ? 0 : nl; hr = nr < 1e-5 ? 0 : nr;
    l.style.transform = `scaleX(${1 - meterPos(hl)})`;
    r.style.transform = `scaleX(${1 - meterPos(hr)})`;
  })));
  // a clip belongs to the mix it happened in
  watch(() => S.path, () => resetMasterClip(), { defer: true });
  return (
    <button class={['masterout', { clip: !!masterClip() }]} title={masterClipTip()} aria-label={masterClipTip()}
      onClick={() => { if (masterClip()) { resetMasterClip(); say(t('a.tb.clipReset')); } }}>
      <span class="mobars" style={{ '--full': FULL_POS }}>
        <span class="mobar"><span ref={l} /></span>
        <span class="mobar"><span ref={r} /></span>
      </span>
      <Show when={masterClip()}>{c => <span class="moclip"><span class="cliplbl">{t('a.tb.clip')} </span>+{c().overDb.toFixed(1)}</span>}</Show>
    </button>
  );
}

/**
 * FL Studio's main volume knob next to the transport: how loud the app plays (the song, pattern and
 * sample previews, the metronome), independent of the Master fader and not part of the project —
 * a per-user setting, not undone and not exported. Drag ↕ (Ctrl or Shift = fine), wheel, Alt+click or middle click = 0 dB.
 */
function MainVolume() {
  onMount(loadProgramVolume);
  const tell = (v: number) => say(t('a.tb.mainVol') + ' · ' + volText(v));
  const set = (v: number) => { setProgramVolume(v); tell(v); };
  const tip = () => t('a.tb.mainVolTip', { v: volText(programVolume()) });
  return (
    <div class="mainvol" title={tip()}>
      <MiniKnob t={programVolume} key="mainvol" title={tip()}
        onStart={() => {}} onChange={set} onEnd={() => {}}
        onReset={() => set(VOL_UNITY)} onWheel={set} />
    </div>
  );
}

/** How often the CPU percentage is reprinted: a figure that changes 60 times a second is unreadable. */
const CPU_TEXT_MS = 250;

/**
 * FL Studio's toolbar CPU meter: how much of each audio buffer's time the engine spends rendering
 * it (near 100 % the output crackles), with the underrun count of its Audio settings. It flashes
 * red when the output runs dry; a click resets the count (like the master clip latch), or, with
 * nothing to reset, opens the audio settings where the buffer size is. Shown only when turned on
 * in Settings → Audio (the bar is short on room); the count is always there.
 */
function CpuMeter() {
  let bar!: HTMLSpanElement;
  let hold = 0, shownW = -1, textAt = 0;
  const [load, setLoad] = createSignal(0);
  const off = () => audioStatus()?.running === false;
  onMount(() => onCleanup(addFrameTask(now => {
    const c = Math.max(0, tele.frame.cpu || 0);
    // the engine already peak-holds per callback; this keeps a spike visible between frames
    hold = Math.max(c, hold * 0.92);
    const w = Math.min(1, hold);
    if (Math.abs(w - shownW) > 0.004) { shownW = w; bar.style.transform = `scaleX(${w})`; }
    if (now - textAt >= CPU_TEXT_MS) { textAt = now; setLoad(hold); }
  })));
  const tip = () => off() ? t('a.tb.cpuOff') : t('a.tb.cpuTip', {
    pct: cpuText(load()), n: underruns(),
    act: underruns() ? t('a.tb.cpuActReset') : t('a.tb.cpuActOpen'),
  });
  const click = () => {
    if (underruns() && !off()) { resetUnderruns(); say(t('a.tb.underrunReset')); }
    else openAudioSettings();
  };
  return (
    <button class={['cpumeter ' + cpuBand(load()), { flash: underrunFlash(), xrun: underruns() > 0, off: off() }]}
      title={tip()} aria-label={tip()} onClick={click}>
      <span class="cpuval mono">{off() ? '—' : cpuText(load())}</span>
      <span class="cpubar"><span ref={bar} /></span>
      <Show when={underruns() > 0 && !off()}><span class="cpuxr mono">{underruns() > 99 ? '99+' : underruns()}</span></Show>
    </button>
  );
}
