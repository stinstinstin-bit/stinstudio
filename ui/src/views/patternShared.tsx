import { isHostTestInstrument } from '../lib/pluginShelf';
import { instrumentDisplayName } from '../lib/brandNames';
// What the Channel Rack and the Piano roll windows share: sizing hooks, the window frame
// (move, resize and focus live in PanelFrame; here: keys that must not reach the playlist), channel and pattern menus.
import { FAMILY, skin } from '../lib/color';
import { createSignal, onCleanup, onMount } from '../lib/reactive';
import { openNebula } from '../state/nebula';
import { t, tName } from '../lib/i18n';
import type { Channel, LoopMode, Note, Pattern, RackMode } from '../api/types';
import { barOf, barsText, burnChannelLoop, channelStepsOf, clearChannel, fillEvery, LANE_RATES, laneRateName, laneRateOf, laneStepsOf, laneUnitOf, loopModeOf, loopStepsOf, notesText, rotate, setChannelLoop } from '../lib/pattern';
import { cleanGroup, rackGroups } from '../lib/rackGroups';
import { ensurePluginScan, pluginScan, runPluginScan } from '../state/pluginScan';
import { isTypingKey } from '../state/typingKeys';
import { commit } from '../state/edit';
import { pickInsert, type InsertChoice } from '../ui/InsertPicker';
import { isRack } from '../lib/stinRack';
import { explodeRack, makeRack, rackOf } from '../state/racks';
import { toggleChannelWindow } from './ChannelWindow';
import {
  addBar, addRack, addHybrid, addKeys, addMusicBox, addPlugin, addResonator, addSynth, audition, chanKindLabel, chanOp, channels, clonePattern, cloneChannel, curPat, deleteChannel,
  deletePattern, gradientChannels, gradientPatterns, type InstrumentPick, newPattern, nextEmptyPattern, openPattern, openRack, openRoll, putBurnLoop, putLaneRate, putLoopAll, putLoopMode, putNotes, recolorPattern, removeBar, renamePattern, scrollPattern, replaceChannel, selectChannel, selectedChannels, setChannel, setCurPattern, splitByChannel,
  rollMoved,
} from '../state/pattern';
import { insName, plain, rawOf, S } from '../state/store';
import { midiOutputs } from '../state/midi';
import { openGradient, openMenu, openRename, say, setU, U, type MenuItem, type PatWin } from '../state/ui';
import { APP_GLYPH, synthCategoryGlyph } from '../ui/menuIcons';
import { pluginDevice } from '../ui/deviceIcons';
import { midiExport, midiImport, musicxmlImport } from '../state/actions';
import { canAutoSample } from '../lib/chop';
import { openAutoSample } from './AutoSampleDialog';
import { chopBy, chopMenuItems, type ChopHow } from '../state/chopImport';

/** Size of an element, tracked. */
export function useSize(el: () => HTMLElement | undefined) {
  const [size, setSize] = createSignal({ w: 0, h: 0 });
  onMount(() => {
    const ro = new ResizeObserver(() => { const e = el(); if (e) setSize({ w: e.clientWidth, h: e.clientHeight }); });
    const e = el(); if (e) ro.observe(e);
    onCleanup(() => ro.disconnect());
  });
  return size;
}

/**
 * Keys typed while a pattern window has the focus never edit the playlist behind it: selection,
 * delete, clipboard, mute (Alt+M) and nudge shortcuts stop here (Space, Ctrl+Z, Ctrl+M = metronome, F-keys and Esc stay global).
 * `own` handles the window's own keys first.
 */
export function guardKeys(e: KeyboardEvent, own?: (e: KeyboardEvent) => void) {
  if (isTypingKey(e)) return; // typing keyboard on: these keys play notes (App handles them)
  own?.(e);
  if (e.cancelBubble) return;
  const m = e.ctrlKey || e.metaKey, k = e.key.toLowerCase();
  if (e.key === 'Delete' || e.key === 'Backspace' || e.key.startsWith('Arrow') || (m && !e.shiftKey && 'abcdxv'.includes(k) && k.length === 1) || (e.altKey && !m && e.code === 'KeyM')) { e.preventDefault(); e.stopPropagation(); }
  // the playlist's tool letters: a window that does not use one must not switch the tool behind it
  else if (!m && !e.altKey && k.length === 1 && 'pbdtce'.includes(k)) e.stopPropagation();
}

/** A pattern window's place, for `PanelFrame`. A move or resize by the user takes the Piano roll
 * out of full screen (it then stays where they put it). */
export function patGeom(key: 'rackWin' | 'rollWin') {
  return {
    geom: () => U[key]!,
    setGeom: (g: Partial<PatWin>) => { if (key === 'rollWin') rollMoved(); setU(key, o => o && { ...o, ...g }); },
  };
}

// ---------------------------------------------------------------- channel menus

export function insLabel(c: Channel): string {
  if (c.insert == null) return '—';
  const i = S.project.inserts.findIndex(m => m.id === c.insert);
  return i <= 0 ? 'M' : String(i);
}
export function insTitle(c: Channel): string {
  if (c.insert == null) return t('b.pe.insAuto');
  const m = S.project.inserts.find(x => x.id === c.insert);
  return t('b.pe.insTo', { name: m ? (m.id === 0 ? 'Master' : m.name) : '?' });
}
/** A channel's mixer box as an insert choice (the same one the channel window's MIXER picker makes). */
export function chanInsertChoice(c: Channel): InsertChoice {
  return { value: c.insert ?? null, nullLabel: t('b.cw.likeClipTrack'), ops: insert => [chanOp(c, { insert })], label: t('b.pe.mixCh'), wheelKey: 'cins' + c.id, free: { name: c.name, color: c.color } };
}

export function insertMenu(c: Channel, x: number, y: number) {
  const items: MenuItem[] = [{ t: 'title', label: t('b.pe.mixChName', { name: c.name }) },
    { t: 'item', label: t('b.pe.clipTrack'), kbd: c.insert == null ? '✓' : '', title: t('b.pe.clipTrackTitle'), act: () => pickInsert(chanInsertChoice(c), null) }, { t: 'sep' }];
  S.project.inserts.forEach(m => items.push({ t: 'item', label: insName(m), kbd: c.insert === m.id ? '✓' : '', act: () => pickInsert(chanInsertChoice(c), m.id) }));
  openMenu(x, y, items, Math.min(window.innerHeight - 20, 60 + items.length * 26));
}

/** Right-click on a channel: piano roll, step fills, rename / colour / clone / delete. */
/**
 * The Output-over-MIDI section (issue #477): each detected port plays the channel OUT over
 * that device (its notes leave as MIDI, the built-in instrument rests), "MIDI channel…"
 * picks the number the notes speak on, "Play locally" goes back to the instrument.
 */
function midiOutItems(c: Channel, x: number, y: number): MenuItem[] {
  const items: MenuItem[] = [];
  if (c.midiOut) {
    items.push({ t: 'item', label: t('b.st.outOff'), act: () => {
      setChannel(c, { midiOut: undefined }, t('b.st.outMidi'));
      say(t('b.st.outOff'));
    } });
  }
  for (const d of midiOutputs()) {
    const on = c.midiOut?.device === d.name;
    items.push({ t: 'item', label: (on ? '✓ ' : '') + d.name, act: () => {
      setChannel(c, { midiOut: { device: d.name, chan: c.midiOut?.chan ?? 0 } }, t('b.st.outMidi'));
      say(t('b.st.outSaid', { name: c.name, device: d.name }));
    } });
  }
  if (c.midiOut) {
    items.push({ t: 'item', label: t('b.st.outChan'), act: () => openRename(x, y, String(c.midiOut!.chan + 1), v => {
      const n = Math.round(Number(v.replace(',', '.')));
      if (!(n >= 1 && n <= 16)) { say(t('b.st.outChanBad')); return; }
      setChannel(c, { midiOut: { device: c.midiOut!.device, chan: n - 1 } }, t('b.st.outChan'));
    }, t('b.st.outChan')) });
  }
  if (!items.length) items.push({ t: 'item', label: t('d.set.noout'), disabled: true, act: () => {} });
  return items;
}

/** Racks: play the selected channels as one, or take this rack apart. */
function rackItems(c: Channel): MenuItem[] {
  if (isRack(c)) return [{ t: 'item', label: t('b.rack.explode'), title: t('b.rack.explodeTip'), act: () => void explodeRack(c) }];
  if (rackOf(c.id)) return [];
  const make = (mode: 'layers' | 'drums') => async () => { const id = await makeRack(selectedChannels(), mode); if (id != null) { selectChannel(id); toggleChannelWindow(id); } };
  return [
    { t: 'item', label: t('b.rack.makeLayers'), title: t('b.rack.makeLayersTip'), act: make('layers') },
    { t: 'item', label: t('b.rack.makeDrums'), title: t('b.rack.makeDrumsTip'), act: make('drums') },
  ];
}
export function chanMenu(c: Channel, x: number, y: number, clipboardItems: MenuItem[]) {
  const pt = curPat(); if (!pt) return;
  // Fill and Shift work inside the channel's loop cell when it has one (anything past the
  // loop would be stored but never play); without a loop the span is the whole pattern
  const span = channelStepsOf(pt, c.id), u = laneUnitOf(pt, c.id);
  const fills = [
    { step: 2, label: t('b.pe.fill2') },
    { step: 4, label: t('b.pe.fill4') },
    { step: 8, label: t('b.pe.fill8') },
  ];
  const edit = (notes: Note[], label: string) => commit([putNotes(pt, notes)], label);
  openMenu(x, y, [
    { t: 'title', label: c.name, detail: chanKindLabel(c), rename: {
      label: t('b.pe.renameChannel'), act: () => openRename(x, y, c.name, v => setChannel(c, { name: v }, t('b.pe.chName'))),
    } },
    { t: 'item', label: 'Piano roll', kbd: 'F7', act: () => openRoll(c.id) },
    ...(c.frozen ? [{ t: 'item', label: t('b.pe.unfreeze'), title: t('b.pe.unfreezeTip'), act: () => {
      setChannel(c, { frozen: undefined }, t('b.pe.unfreeze'));
      say(t('b.pe.unfrozeSay', { name: c.name }));
    } } as MenuItem] : []),
    { t: 'sub', label: t('b.pe.replace'), items: instrumentItems(p => replaceChannel(c, p), findFrom(opener => void openNebula(c.id, opener)), how => void chopBy(how, { replace: c }, { x, y })) },
    ...clipboardItems,
    { t: 'sep' },
    { t: 'chips', label: t('b.pe.fillEvery'), options: fills.map(({ step }) => String(step)), active: -1,
      optionLabels: fills.map(({ label }) => label),
      pick: i => edit(fillEvery(pt.notes, c.id, span, fills[i].step, u), t('b.pe.fill')) },
    { t: 'item', label: t('b.pe.shiftL'), kbd: 'Shift+Ctrl+←', act: () => edit(rotate(pt.notes, c.id, span, -1, u), t('b.pe.shiftSteps')) },
    { t: 'item', label: t('b.pe.shiftR'), kbd: 'Shift+Ctrl+→', act: () => edit(rotate(pt.notes, c.id, span, 1, u), t('b.pe.shiftSteps')) },
    { t: 'sub', label: t('b.rk.lane'), items: laneItems(pt, c, false) },
    ...(loopStepsOf(pt, c.id) ? [burnItem(pt, c)] : []),
    { t: 'item', label: t('b.pe.clear'), disabled: !pt.notes.some(n => n.ch === c.id), act: () => edit(clearChannel(pt.notes, c.id), t('b.pe.clearCh')) },
    { t: 'sep' },
    { t: 'item', label: t('b.pe.preview'), kbd: t('b.pe.ctrlClick'), act: () => audition(c.id, undefined, 0.8, true) },
    { t: 'sub', label: 'MIDI / MusicXML', items: [
      { t: 'item', label: t('d.midi.mnImportCh'), title: t('d.midi.mnImportChTip'), act: () => void midiImport({ into: { pattern: pt.id, ch: c.id } }) },
      { t: 'item', label: t('d.xml.mnImportCh', { name: c.name }), title: t('d.xml.mnImportChTip'), act: () => void musicxmlImport({ into: { pattern: pt.id, ch: c.id } }) },
      { t: 'sec', label: t('b.st.outMidi') },
      ...midiOutItems(c, x, y),
    ] },
    { t: 'sub', label: t('b.rk.groupMenu'), items: groupItems(c, x, y) },
    { t: 'swatches', current: c.color, pick: col => setChannel(c, { color: col }, t('b.pe.chColor')) },
    ...((() => {
      const sel = selectedChannels();
      if (sel.length < 2) return [];
      const from = sel[0].color || FAMILY.melodic, to = sel[sel.length - 1].color || FAMILY.vocals;
      return [{ t: 'item', label: t('a.ui.gradient'), act: () => openGradient(x, y, from, to, sel.length, cols => gradientChannels(sel.map(v => v.id), cols)) } as MenuItem];
    })()),
    { t: 'item', label: t('b.pe.clone'), kbd: 'Alt+C', act: () => cloneChannel(c) },
    ...rackItems(c),
    // Chop's auto-sampling: the instrument played note by note into a new Chop Multi
    ...(canAutoSample(c) ? [{ t: 'item', label: t('c.as.menu'), title: t('c.as.menuTip'), act: () => openAutoSample(c.id) } as MenuItem] : []),
    { t: 'sep' },
    { t: 'item', label: t('b.pe.delete'), danger: true, act: () => deleteChannel(c) },
  ], 520);
}

/**
 * The op that gives a row a lane length of `at` of its own steps (FL 20.1's channel looping,
 * Studio One's lane length): shorter than the pattern loops the first `at` steps, the whole
 * pattern clears the loop. `from`: the pattern to start from (a drag starts from where it began,
 * so notes a shorter loop trimmed come back when it grows again).
 */
export function setLaneLength(pt: Pattern, c: Channel, at: number, from: Pattern = rawOf(pt)) {
  const loop = at >= laneStepsOf(from, c.id) ? 0 : at;
  return { op: 'putPattern' as const, pattern: plain(setChannelLoop(from, c.id, loop)) };
}
function applyLaneLength(pt: Pattern, c: Channel, at: number) {
  const max = laneStepsOf(rawOf(pt), c.id);
  commit([setLaneLength(pt, c, at)], t(at >= max ? 'b.rk.loopClear' : 'b.rk.loopSet'));
  say(at >= max ? t('b.rk.laneFull', { name: c.name, n: max }) : t('b.rk.loopSaid', { n: at, name: c.name }));
}
/** FL's loop points: no loop, or the loop ends at the next step, beat or bar after the channel's last note. */
const LOOP_MODES = ['off', 'step', 'beat', 'bar'] as const;
const MODE_KEYS = { off: 'b.rk.modeOff', step: 'b.rk.modeStep', beat: 'b.rk.modeBeat', bar: 'b.rk.modeBar' } as const;
const MODE_TIPS = { off: 'b.rk.modeOffTip', step: 'b.rk.modeStepTip', beat: 'b.rk.modeBeatTip', bar: 'b.rk.modeBarTip' } as const;

/** The Channel Rack's loop button (FL): every channel with notes loops at the next bar after them; again, no loops. */
export function toggleLoopAll(pt: Pattern) {
  const on = Object.keys(rawOf(pt).channelLoops ?? {}).length > 0;
  if (on) { commit([putLoopAll(pt, null)], t('b.rk.loopAllOff')); say(t('b.rk.loopAllOffSaid')); return; }
  if (!pt.notes.length) { say(t('b.rk.loopAllEmpty')); return; }
  commit([putLoopAll(pt, 'bar')], t('b.rk.loopAllOn'));
  say(t('b.rk.loopAllSaid', { unit: t('b.rk.modeBar').toLowerCase() }));
}
/** The loop button's right-click menu: every channel at bar, beat or step; off; burn the loops into steps. */
export function loopAllMenu(pt: Pattern, x: number, y: number) {
  const any = Object.keys(rawOf(pt).channelLoops ?? {}).length > 0;
  const all = (mode: LoopMode) => () => { commit([putLoopAll(pt, mode)], t('b.rk.loopAllOn')); say(t('b.rk.loopAllSaid', { unit: t(MODE_KEYS[mode]).toLowerCase() })); };
  openMenu(x, y, [
    { t: 'title', label: t('b.rk.loopAll') },
    { t: 'item', label: t('b.rk.loopAllBar'), disabled: !pt.notes.length, act: all('bar') },
    { t: 'item', label: t('b.rk.loopAllBeat'), disabled: !pt.notes.length, act: all('beat') },
    { t: 'item', label: t('b.rk.loopAllStep'), disabled: !pt.notes.length, act: all('step') },
    { t: 'sep' },
    { t: 'item', label: t('b.rk.loopAllBurn'), title: t('b.rk.loopBurnTip'), disabled: !any, act: () => {
      let p = rawOf(pt);
      for (const k of Object.keys(p.channelLoops ?? {})) p = burnChannelLoop(p, Number(k));
      commit([{ op: 'putPattern', pattern: plain(p) }], t('b.rk.loopBurn'));
      say(t('b.rk.loopAllBurnt'));
    } },
    { t: 'item', label: t('b.rk.loopAllOff'), disabled: !any, act: () => { commit([putLoopAll(pt, null)], t('b.rk.loopAllOff')); say(t('b.rk.loopAllOffSaid')); } },
  ]);
}

/** Lengths offered as chips: short cycles first, then a beat or two of the lane. */
const lanePresets = (rate: number, max: number) => [...new Set([1, 2, 3, 4, 5, 6, 7, 8, rate * 3, rate * 4])].filter(l => l < max).sort((a, b) => a - b);
/**
 * A row's lane (its length and step size), as menu items: the step size (1/8 … 1/32, triplets
 * included), the length in its own steps, and, for a loop, burning its repeats into steps.
 */
const burnItem = (pt: Pattern, c: Channel): MenuItem => ({
  t: 'item', label: t('b.rk.loopBurn'), title: t('b.rk.loopBurnTip'),
  act: () => { commit([putBurnLoop(pt, c.id)], t('b.rk.loopBurn')); say(t('b.rk.loopBurnSaid', { name: c.name })); },
});
/** `burn`: offer burning a loop's repeats here too (the row menu has its own entry). */
function laneItems(pt: Pattern, c: Channel, burn = true): MenuItem[] {
  const raw = rawOf(pt), rate = laneRateOf(raw, c.id), loop = loopStepsOf(raw, c.id), max = laneStepsOf(raw, c.id);
  const presets = lanePresets(rate, max);
  const rates = [...LANE_RATES];
  return [
    { t: 'chips', label: t('b.rk.laneStep'), options: rates.map(laneRateName), active: rates.indexOf(rate as typeof rates[number]), close: true,
      pick: i => {
        if (rates[i] === rate) return;
        commit([putLaneRate(pt, c.id, rates[i])], t('b.rk.laneStepGest'));
        say(t('b.rk.laneStepSaid', { name: c.name, rate: laneRateName(rates[i]) }));
      } },
    { t: 'chips', label: t('b.rk.loopPoint'), options: LOOP_MODES.map(m => t(MODE_KEYS[m])), optionLabels: LOOP_MODES.map(m => t(MODE_TIPS[m])),
      active: LOOP_MODES.indexOf(loopModeOf(raw, c.id) ?? 'off'), close: true,
      pick: i => {
        const m = LOOP_MODES[i], mode = m === 'off' ? null : m;
        if (mode === loopModeOf(raw, c.id) && (mode || !loop)) return;
        commit([putLoopMode(pt, c.id, mode)], t(mode ? 'b.rk.loopSet' : 'b.rk.loopClear'));
        say(mode ? t('b.rk.loopModeSaid', { name: c.name, unit: t(MODE_KEYS[mode]).toLowerCase() }) : t('b.rk.loopOffSaid', { name: c.name }));
      } },
    { t: 'sec', label: t('b.rk.laneLength') },
    { t: 'item', label: t('b.rk.laneWhole', { n: max }), checked: loop === 0, act: () => { if (loop) applyLaneLength(pt, c, max); } },
    ...(presets.length ? [{ t: 'chips', label: t('b.rk.loop'), options: presets.map(String), active: presets.indexOf(loop), close: true,
      pick: (i: number) => { if (presets[i] !== loop) applyLaneLength(pt, c, presets[i]); } } as MenuItem] : []),
    ...(loop && burn ? [burnItem(pt, c)] : []),
    { t: 'sec', label: t('b.rk.laneHint') },
  ];
}

/** FL's filter groups: put the channel in an existing group, a new one, or none. */
function groupItems(c: Channel, x: number, y: number): MenuItem[] {
  const groups = rackGroups(channels());
  const put = (g: string | undefined) => {
    setChannel(c, { group: g }, t('b.rk.groupSetGest'));
    say(g ? t('b.rk.groupJoined', { name: c.name, group: g }) : t('b.rk.groupLeft', { name: c.name }));
  };
  return [
    ...groups.map((g): MenuItem => ({ t: 'item', label: g.name, checked: c.group === g.name, act: () => put(g.name) })),
    ...(groups.length ? [{ t: 'sep' } as MenuItem] : []),
    { t: 'item', label: t('b.rk.groupNew'), act: () => openRename(x, y, '', v => { const g = cleanGroup(v); if (g) put(g); }, t('b.rk.groupNewTitle')) },
    { t: 'item', label: t('b.rk.groupClear'), disabled: !c.group, act: () => put(undefined) },
  ];
}

/** Presets and an initialized patch for each of the two editable synth engines. */
function presetItems(kind: 'synth' | 'hybrid', pick: (p: InstrumentPick) => void): MenuItem[] {
  const synth = S.catalog?.[kind];
  if (!synth) return [];
  const items: MenuItem[] = [];
  for (const category of synth.categories) {
    const presets = synth.presets.filter(p => p.category === category);
    if (!presets.length) continue;
    const glyph = synthCategoryGlyph(category);
    items.push({ t: 'sub', label: tName(category), glyph, items: presets.map(p => ({
      t: 'item', label: tName(p.name), glyph, act: () => pick({ kind, preset: p.name }),
    })) });
  }
  items.push({
    t: 'item', label: t(kind === 'synth' ? 'b.pe.menuSynthEmpty' : 'b.pe.menuHybridEmpty'),
    device: { t: 'inst', kind }, act: () => pick({ kind, preset: null }),
  });
  return items;
}

/** Leave room for stock instruments and scan actions on laptop screens. */
const MAX_GROUPS = 12;
const PAGE_SIZE = 18;

function pluginItems(pick: (p: InstrumentPick) => void): MenuItem[] {
  const r = pluginScan();
  if (!r) return [{ t: 'item', label: t('b.pe.menuPluginsScanning'), disabled: true, act: () => {} }];
  const list = (r.instruments ?? []).filter(p => !isHostTestInstrument(p));
  const item = (p: (typeof list)[number]): MenuItem => ({
    t: 'item', label: p.name, device: pluginDevice(p, true), title: [p.vendor, p.category, p.path].filter(Boolean).join(' · '),
    act: () => pick({ kind: 'plugin', plugin: p }),
  });
  const items: MenuItem[] = [];
  if (!list.length) items.push({ t: 'item', label: t('b.pe.menuPluginsNone'), title: t('b.pe.menuPluginsNoneTip'), disabled: true, act: () => {} });
  else if (list.length <= PAGE_SIZE) items.push(...list.map(item));
  else {
    // Name ranges also work for one huge vendor or hundreds of different vendors.
    const order = new Intl.Collator(undefined, { numeric: true });
    const sorted = [...list].sort((a, b) => order.compare(a.name, b.name));
    function ranges(plugins: typeof sorted): MenuItem[] {
      const size = Math.max(PAGE_SIZE, Math.ceil(plugins.length / MAX_GROUPS));
      const groups: MenuItem[] = [];
      for (let i = 0; i < plugins.length; i += size) {
        const group = plugins.slice(i, i + size);
        const first = group[0].name;
        const last = group[group.length - 1].name;
        groups.push({ t: 'sub', label: first === last ? first : `${first} – ${last}`,
          items: group.length <= PAGE_SIZE ? group.map(item) : ranges(group) });
      }
      return groups;
    }
    items.push(...ranges(sorted));
  }
  items.push({ t: 'item', label: t('b.pe.menuRescan'), title: t('b.pe.menuRescanTip'), act: () => {
    say(t('b.pe.rescanning'));
    void runPluginScan(true).then(s => say(t('b.pe.rescanDone', { n: (s.instruments ?? []).length })));
  } });
  return items;
}

/** The instruments a channel can play, the same list for "+ Channel" and Replace: StinStudio's own
 *  instruments, the sample browser (drop a sample on a channel to replace it), then the plugins. */
/** Nebula opened from a menu: the control that had the focus when the menu opened gets it back when
 *  Nebula closes (the menu item that opened it is gone by then). Call it while building the menu. */
function findFrom(open: (opener: HTMLElement | null) => void): () => void {
  const a = document.activeElement as HTMLElement | null;
  const opener = a && a !== document.body ? a : null;
  return () => open(opener?.isConnected ? opener : null);
}
/** `find`: opens Nebula for this menu (to add a channel, or to replace one); `chop`: makes a Chop channel (an instrument
 *  file, a folder of samples or one sample) where this menu adds or replaces one; `rack`: adds an empty rack. */
function stockInstrumentItems(pick: (p: InstrumentPick) => void, find?: () => void, chop?: (how: ChopHow) => void, rack?: (mode: RackMode) => void): MenuItem[] {
  const stock: MenuItem[] = [];
  if (find) stock.push({ t: 'item', label: t('d.neb.menu'), glyph: APP_GLYPH.findSound, title: t('d.neb.menuTip'), act: find }, { t: 'sep' });
  const synth = presetItems('synth', pick);
  if (synth.length) stock.push({ t: 'sub', label: t('b.pe.menuSynth'), device: { t: 'inst', kind: 'synth' }, items: synth });
  stock.push({ t: 'item', label: 'StinStudio Instruments', device: { t: 'inst', kind: 'keys' }, act: () => pick({ kind: 'keys' }) });
  const hybrid = presetItems('hybrid', pick);
  if (hybrid.length) stock.push({ t: 'sub', label: instrumentDisplayName('hybrid', 'Hybrid'), device: { t: 'inst', kind: 'hybrid' }, items: hybrid });
  stock.push(
    { t: 'item', label: t('b.pe.menuMusicBoxShort'), device: { t: 'inst', kind: 'musicbox' }, act: () => pick({ kind: 'musicbox' }) },
    { t: 'item', label: t('b.pe.menuResonatorShort'), device: { t: 'inst', kind: 'resonator' }, act: () => pick({ kind: 'resonator' }) },
    ...(chop ? [{ t: 'sub', label: t('c.ci.menu'), items: chopMenuItems(chop) } as MenuItem] : []),
    ...(rack ? [{ t: 'sub', label: t('b.rack.name'), device: { t: 'fx', kind: 'stinRack' }, items: [
      { t: 'item', label: t('b.rack.addLayers'), title: t('b.rack.addLayersTip'), act: () => rack('layers') },
      { t: 'item', label: t('b.rack.addDrums'), title: t('b.rack.addDrumsTip'), act: () => rack('drums') },
    ] } as MenuItem] : []),
    { t: 'sep' },
    { t: 'item', label: t('b.pe.menuBrowseSamples'), glyph: APP_GLYPH.open, act: () => setU({ pickOpen: true, browserTab: 'library' }) },
    { t: 'sep' },
    { t: 'sec', label: t('b.pe.menuPlugins') },
  );
  return stock;
}
function instrumentItems(pick: (p: InstrumentPick) => void, find?: () => void, chop?: (how: ChopHow) => void): MenuItem[] {
  ensurePluginScan();
  return [...stockInstrumentItems(pick, find, chop), ...pluginItems(pick)];
}

export function addChannelMenu(x: number, y: number) {
  const add = (p: InstrumentPick) => {
    const before = U.selCh;
    if (p.kind === 'synth') addSynth(p.preset);
    else if (p.kind === 'hybrid') addHybrid(p.preset);
    else if (p.kind === 'keys') addKeys();
    else if (p.kind === 'musicbox') addMusicBox();
    else if (p.kind === 'resonator') addResonator();
    else if (p.kind === 'plugin') addPlugin(p.plugin);
    // Open the instrument immediately so it can be played and edited.
    if (U.selCh != null && U.selCh !== before) toggleChannelWindow(U.selCh);
  };
  // a Chop channel opens like any new channel once its instrument has loaded
  const chop = (how: ChopHow) => void chopBy(how, {}, { x, y }).then(id => { if (id != null) toggleChannelWindow(id); });
  const stock = stockInstrumentItems(add, findFrom(opener => void openNebula(undefined, opener)), chop, mode => toggleChannelWindow(addRack(mode)));
  openMenu(x, y, [...stock, ...pluginItems(add)], 0);
  const menu = U.menu;
  if (!pluginScan()) {
    // The rack starts scanning on mount. Keep this menu open and update it when that scan arrives.
    void runPluginScan(false).then(() => {
      if (menu && U.menu === menu) setU('menu', 'items', [...stock, ...pluginItems(add)]);
    });
  }
}

// ---------------------------------------------------------------- pattern menu

/** F2: rename the current pattern in a small box at (x, y). */
export function renameCurrent(x: number, y: number) {
  const pt = curPat(); if (!pt) return;
  openRename(x, y, pt.name, v => renamePattern(pt, v));
}


/** What can be done to one pattern: rename, clone, split by channel, length, colour, delete. */
export function patItems(p: Pattern, x: number, y: number): MenuItem[] {
  const last = S.project.patterns.length < 2;
  return [
    { t: 'item', label: t('b.pm.rename'), kbd: p.id === curPat()?.id ? 'F2' : undefined, act: () => openRename(x, y, p.name, v => renamePattern(p, v)) },
    { t: 'item', label: t('b.pm.clone'), kbd: p.id === curPat()?.id ? 'Shift+Ctrl+C' : undefined, act: () => clonePattern(p) },
    { t: 'item', label: t('b.pm.split'), disabled: new Set(p.notes.map(n => n.ch)).size < 2, title: t('b.pm.splitTitle'), act: () => splitByChannel(p) },
    { t: 'item', label: t('d.midi.mnExportPat'), disabled: !p.notes.length, act: () => void midiExport(p.id) },
    { t: 'item', label: t('b.pm.addBar'), kbd: barsText(p.len / barOf(p)), act: () => addBar(p) },
    { t: 'item', label: t('b.pm.removeBar'), disabled: p.len <= 4, title: t('b.pm.removeBarTitle'), act: () => removeBar(p) },
    { t: 'swatches', current: p.color, pick: col => recolorPattern(p, col) },
    { t: 'sep' },
    { t: 'item', label: t('b.pm.delete'), danger: true, disabled: last, title: last ? t('b.pm.lastOne') : '', act: () => deletePattern(p) },
  ];
}
/** Right-click on a pattern in the browser (FL's picker panel): open it, then everything in `patItems`. */
export function patternItemMenu(p: Pattern, x: number, y: number) {
  const sel = S.project.patterns.filter(v => U.patSel.includes(v.id));
  const grad: MenuItem[] = sel.length >= 2 && U.patSel.includes(p.id)
    ? [{ t: 'item', label: t('a.ui.gradient'), act: () => openGradient(x, y, sel[0].color || FAMILY.melodic, sel[sel.length - 1].color || FAMILY.vocals, sel.length, cols => gradientPatterns(sel.map(v => v.id), cols)) }]
    : [];
  const items: MenuItem[] = [{ t: 'title', label: p.name }, { t: 'item', label: t('b.pm.open'), act: () => openPattern(p.id) }, ...grad, { t: 'sep' }, ...patItems(p, x, y)];
  openMenu(x, y, items, 40 + items.length * 26);
}

/** The pattern selector's menu (toolbar and Channel Rack title): pick, new, clone, rename, colour, split, delete. */
/** The pattern picker. From the toolbar (`showRack`), picking or making a pattern also opens the
 *  Channel Rack, where a pattern is edited; from the rack or the Piano roll it only switches. */
export function patternMenu(x: number, y: number, showRack = false) {
  const cur = curPat();
  const andRack = (f: () => void) => () => { f(); if (showRack) openRack(); };
  const items: MenuItem[] = [{ t: 'title', label: t('b.pm.title') }];
  S.project.patterns.forEach((p, i) => items.push({
    t: 'item', label: (i < 9 ? i + 1 + ' · ' : '') + p.name, icon: 'M5 5h14v14H5z', iconColor: p.color,
    kbd: p.id === cur?.id ? '✓' : p.notes.length ? barsText(p.len / barOf(p)) : t('b.pm.empty'),
    act: andRack(() => setCurPattern(p.id)),
  }));
  items.push({ t: 'sep' },
    { t: 'item', label: t('b.pat.new'), act: andRack(newPattern) },
    { t: 'item', label: t('b.pm.nextEmpty'), kbd: 'F4', act: andRack(nextEmptyPattern) });
  if (cur) items.push({ t: 'sep' }, { t: 'title', label: cur.name }, ...patItems(cur, x, y));
  const h = Math.min(window.innerHeight - 20, 40 + items.length * 26);
  openMenu(x, y, items, h);
}

/** "3 notes · 2 bars" for status lines. */
export const patSummary = () => { const pt = curPat(); return pt ? notesText(pt.notes.length) + ' · ' + barsText(pt.len / barOf(pt)) : ''; };

/** The pattern an editor window shows, as a chip: its colour and name; a click lists the patterns. One for the Channel rack and the Piano roll. */
export function PatternChip(props: { pat: Pattern }) {
  // the wheel over the chip steps through the patterns, past the last one into a new blank one (FL)
  let acc = 0;
  const wheel = (e: WheelEvent) => {
    e.preventDefault();
    acc += e.deltaY || e.deltaX;
    if (Math.abs(acc) < 40) return;
    scrollPattern(acc > 0 ? 1 : -1); acc = 0;
  };
  return (
    <button class="patname" title={t('b.rk.patTitle')} onWheel={wheel} onClick={e => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); patternMenu(r.left, r.bottom + 4); }}>
      <span class="sw" style={{ background: skin(props.pat.color) }} /><span class="ell">{props.pat.name}</span>
      <svg width="8" height="8" viewBox="0 0 8 8"><path d="M1 2.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.3" /></svg>
    </button>
  );
}
