import { detectedPitchKeyParams, isPitchCorrect } from '../lib/suite';
import { fxDisplayName } from '../lib/brandNames';
// Commands shared by the toolbar, keyboard, menus and views.
import { FAMILY } from '../lib/color';
import type { MasterListenResult, StretchMode } from '../api/types';
import { stretchMode } from '../lib/stretchModes';
import { fxChainsOp, newFxChain } from './racks';
import { allFx, rackHolding, renumberFx } from '../lib/fxTree';
import { coverSavedTo } from '../lib/exportCover';
import { newProjectIdentity, projectId as projectInstanceId, projectSavedTo, recheckProjectKey } from './keySuggest';
import { setKeyOp } from './songKey';
import { batch, createSignal } from '../lib/reactive';
import { shownFloating } from './winOrder';
import { be } from '../api/backend';
import { t, tName } from '../lib/i18n';
import { PLUGIN_FORMAT_LABEL, VOL_UNITY, type AnyBuiltinKind, type PluginInfo, type Clip, type Fx, type Id, type Insert, type Op, type RecoveredProject, type Track } from '../api/types';
import { copyPattern, MAX_LOOP_NOTES } from '../lib/pattern';
import { clampMove, clipBounds, copyClip, duplicateSpan, insertTrackOps, moveClips, muteOps, newClip, pasteClips, sliceClip, TOTAL } from '../lib/clipOps';
import { planSmartTracks } from '../lib/smartTrack';
import { planMergePatternClips } from '../lib/mergePatterns';
import { consolidateClips, consolidatedTrack } from '../lib/consolidate';
import { parseViews, rememberView, viewFor } from '../lib/projView';
import { clamp, fmtPos } from '../lib/format';
import { compiledSig } from '../lib/signatures';
import { createMemo } from 'solid-js';
import { loadPreset as loadPresetFx, newFx, presetInfo, presetList } from '../lib/presets';
import { snapName, snapRes } from '../lib/snap';
import { samePath } from '../lib/paths';
import { exclusiveSoloOps, toggleLight } from '../lib/audibility';
import { clipsClip, localAudio, missingSources, planClips, sameSource, type ClipsClip } from '../lib/songClip';
import { newSynthChannel } from '../lib/synth';
import { shareClip, takeClips, whenLooked } from './songClipboard';
import { ownCopies, ownPieces } from '../lib/instrumentTracks';
import { forgetTime } from './timeSel';
import { armOps } from './trackInput';
import { groupOps, regroupCopies, ungroupOps, withGroups } from '../lib/clipGroups';
import { groupHeads, groupLanes, leads, planStep, planTrackMove, reorderTrackOps, setFolded, toggleGroupAbove } from '../lib/trackGroups';
import { keyError } from '../lib/routing';
import { isDefaultInsertName } from '../lib/mixer';
import { deletePoints } from '../lib/envEdit';
import { MASTER_TARGETS } from '../lib/master';
import { acceptReply, commit, endWheelGestures, enqueue, inGesture, projectRevision, resync } from './edit';
import { flushNotebook } from './notebook';
import { clearPeaks } from './peaks';
import { addChannelOps, forgetAuditioned, modePattern, openRack, patMode, setPatMode, stopPreview, togglePreview } from './pattern';
import { allocId, anyTrackSolo, findFx, heardInserts, insName, plain, rawOf, S, setTransport } from './store';
import { closeDeviceDock, say, setU, shiftTakesOpen, tucked, U, type SampleTarget } from './ui';
import { dismissNotice, notify } from './notice';
import { warnIfBluetooth, warnIfNoAudio } from './audioWatch';
import { midiStatus } from './midi';
import { typingOn } from './typingKeys';
import { recTarget, recUntil } from '../lib/recTarget';
import { curBeat, markPlayCmd } from './telemetry';
import { confirmRecover, confirmUnsaved } from '../ui/Confirm';
import { closeEditor as closePluginWindow, editorOpen as pluginWindowOpen, showPlugin } from './pluginWindows';

/** The signature map the song positions read: bar numbers follow the meters. */
const sigs = createMemo(() => compiledSig(S.project.sigPoints));
import { refreshRecent } from './recent';
import { libPath } from '../lib/factory';
import { starterOps, starterSources, starterStyle, styleFiles, type StarterId, type StarterSources } from './starter';

// ---------- transport ----------
/** Recording is on but no track is armed: the engine plays and records nothing. */
/** The name of the track a recording from `from` goes to (see `recTarget`), or "a new track". */
export function recTargetName(from: number): string {
  const i = recTarget(S.project, from, recUntil(S.project));
  return i === 'new' ? t('d.act.newTrack') : S.project.tracks[i].name;
}
export async function play(from = U.start) {
  recStarts = false;
  if (!warnIfNoAudio() && recordsMic()) warnIfBluetooth();
  if (U.patPlaying) await stopPreview();
  markPlayCmd();
  setU('playing', true);
  try {
    const dest = S.transport.rec ? recTargetName(from) : '';
    await be().transportPlay(from); markPlayCmd(); setU('playing', true); setTransport({ playing: true });
    say(!S.transport.rec ? 'Play' : t('d.act.recon', { name: dest }));
  }
  catch (e) { setU('playing', false); say(t('d.act.playerr', { err: String(e) })); }
}
/** `rewind` also moves the start marker (and the stopped playhead) to the beginning of the song. */
export async function stop(rewind = false) {
  // Stop while nothing plays (the second press) also cuts what still rings: reverb and delay tails, held notes, a preview
  const again = !U.playing && !U.patPlaying;
  if (U.patPlaying) await stopPreview();
  markPlayCmd();
  setU('playing', false);
  if (rewind) setU('start', 0);
  try { await be().transportStop(); markPlayCmd(); setU('playing', false); setTransport({ playing: false }); }
  catch (e) {
    // the engine stopped anyway; the error is a recording it could not write to disk
    setTransport({ playing: false });
    notify(t('d.act.stoperr', { err: String(e) }));
    return;
  }
  if (again) return silence(rewind);
  say(rewind ? t('d.act.stop.rew') : 'Stop');
}
/** Ctrl+H / the second Stop (FL's "Stop sound"): silence every tail still ringing. Not an edit. */
export async function silence(rewound = false) {
  if (U.patPlaying) await stopPreview();
  try { await be().transportSilence(); } catch (e) { console.warn(e); }
  if (U.previewPath != null) setU('previewPath', null);
  say(t(rewound ? 'd.act.silence.rew' : 'd.act.silence'));
}
/**
 * PAT mode with Record on records into the looping pattern when Record captures notes and there is
 * something to play them on (a MIDI keyboard, or the computer keyboard as piano) (FL); any other
 * recording runs the song.
 */
export const patRecords: () => boolean = () => patMode() && S.transport.rec && S.transport.recNotes && !resampling() && (!!midiStatus()?.connected || typingOn());
/** Space: stop whatever plays; else PAT mode loops the current pattern, SONG mode plays the song
 * (a recording that is not PAT-mode notes runs the song, and the lit mode says so). */
export function togglePlay() {
  if (U.playing) return stop();
  if (U.patPlaying) return stopPreview().then(() => say('Stop'));
  const p = patMode() && (!S.transport.rec || patRecords()) ? modePattern() : undefined;
  if (p) return togglePreview(p.id);
  if (S.transport.rec && patMode()) setPatMode(false);
  // SONG with an empty playlist would play silence: switch to PAT (the lit mode is always what
  // plays) and offer to put the pattern in the song
  const cur = modePattern();
  if (!S.transport.rec && !S.project.clips.length && cur?.notes.length) {
    setPatMode(true);
    const id = cur.id;
    notify(t('d.act.songEmpty', { name: cur.name }), [{ label: t('d.act.addToSong'), act: () => addPatternToSong(id) }]);
    return togglePreview(id);
  }
  return play();
}
/** Puts pattern `id` in the playlist at bar 1, on the first track with room for it (one undo step). */
export function addPatternToSong(id: Id) {
  const p = S.project.patterns.find(x => x.id === id); if (!p) return;
  const len = Math.min(p.len, TOTAL);
  const free = (i: number) => !S.project.clips.some(c => c.track === i && c.start < len && c.start + c.len > 0);
  const track = S.project.tracks.findIndex((_, i) => free(i));
  if (track < 0) return say(t('d.act.noFreeTrack'));
  const nc: Clip = newClip(allocId(), track, 0, len, 'pat', id);
  commit([{ op: 'putClips', clips: [nc] }], t('a.pl.insertClip'));
  say(t('d.act.addedToSong', { name: p.name, track: S.project.tracks[track].name }));
}
/**
 * The PAT / SONG switch (L): while something plays, what plays switches with it (FL) — the song
 * hands over to the current pattern's loop, the loop to the song from its start marker. A
 * recording keeps going.
 */
export function switchMode(on: boolean) {
  if (on === patMode()) return;
  setPatMode(on);
  if (S.transport.rec && U.playing) return;
  if (on && U.playing) { const p = modePattern(); if (p) return togglePreview(p.id); }
  else if (!on && U.patPlaying) return play(U.start);
}
/**
 * A click on the playlist's time ruler (FL): SONG mode from there. A pattern loop that is
 * playing hands over to the song at that position, so moving between them needs no L key.
 */
export function seekSong(b: number) {
  const from = Math.max(0, b);
  if (patMode()) setPatMode(false);
  if (U.patPlaying) { setU('start', from); void play(from); return; }
  seek(from);
}
/**
 * A press on the playlist's grid: working there is working on the song, so SONG lights up and
 * Space plays what is being arranged. A pattern loop that is playing keeps playing (the lit mode
 * is always what plays); the ruler hands it over to the song.
 */
export function songHere() {
  if (patMode() && !U.patPlaying) setPatMode(false);
}
/** Play / stop the song from the start marker, whatever PAT / SONG says (the pitch editor: a vocal is
 *  heard in its song, never alone in a pattern loop). */
export function toggleSong() {
  if (U.playing) return stop();
  if (U.patPlaying) void stopPreview();
  if (patMode()) setPatMode(false);
  return play(U.start);
}
export function seek(b: number) {
  setU('start', Math.max(0, b));
  if (U.playing) void be().transportPlay(U.start);
  say('Start: ' + fmtPos(U.start, sigs()));
}
export async function setTransportFlag(k: 'metro' | 'countIn' | 'rec' | 'monitor', v: boolean) {
  setTransport({ [k]: v });
  try { const t = await be().transportSet({ [k]: v }); setTransport(t); } catch (e) { say(t('d.act.err', { err: String(e) })); }
}
/** "Record vocals" has just armed everything: the next press of Record starts the take (pick a sound, press Record, rap)
 *  instead of switching Record off again. One press only. */
let recStarts = false;
export const recordStartsTake = () => { recStarts = true; };
/** Record is on and captures the microphone. */
/** Record pressed with a part of a take selected: records just that part again (state/redoLine.ts). True when it did. */
let redoSelected: () => boolean = () => false;
export const setRedoSelected = (f: () => boolean) => { redoSelected = f; };
const recordsMic = () => S.transport.rec && S.transport.recAudio && !resampling();
export async function toggleRec() {
  if (!U.playing && !U.patPlaying && !(patMode() && (midiStatus()?.connected || typingOn())) && redoSelected()) return;
  if (recStarts && S.transport.rec && !U.playing && !U.patPlaying) {
    if (patMode()) setPatMode(false);
    return play();
  }
  recStarts = false;
  const on = !S.transport.rec;
  const dest = recTargetName(U.playing ? curBeat() : U.start);
  await setTransportFlag('rec', on);
  if (on && recordsMic() && !patRecords()) warnIfBluetooth();
  const pat = on && patRecords() ? modePattern() : undefined;
  if (pat) return say(t(U.patPlaying ? 'd.act.recPatNow' : 'd.act.recPat', { name: pat.name }));
  say(!on ? (U.playing || U.patPlaying ? 'Punch out' : t('d.act.recoff'))
    : U.playing ? t('d.act.punchin', { name: dest })
    : t(S.transport.countIn ? 'd.act.recspace.ci' : 'd.act.recspace', { name: dest }));
}
// ---- the recording filter (FL's right-click on Record): what a recording captures. A setting of
// this computer, not of the song: kept in localStorage and handed to the engine at start-up.
const REC_FILTER_KEY = 'wave.recFilter';
/** Ticks or unticks one kind; one input kind stays on unless automation captures instead. */
export async function setRecFilter(kind: 'audio' | 'notes', on: boolean) {
  const cur = { audio: S.transport.recAudio, notes: S.transport.recNotes }, next = { ...cur, [kind]: on };
  if (!next.audio && !next.notes && !S.transport.recAutomation) return say(t('d.act.recFilterLast'));
  try {
    const tr = await be().transportSet({ recAudio: next.audio, recNotes: next.notes });
    setTransport(tr);
    saveRecFilter();
    say(t('d.act.recFilter', { what: recFilterName() }));
  } catch (e) { say(t('d.act.err', { err: String(e) })); }
}
/** Whether Record captures the app's own output (a resample) instead of the audio input. */
export const resampling = () => S.transport.recAudio && S.transport.recSource >= 0;
/** The output a resample records: the chosen insert's name, else the master. */
export const resampleName = (id: Id) => { const m = id > 0 ? S.project.inserts.find(x => x.id === id) : undefined; return m ? insName(m) : t('a.tb.resMaster'); };
/** Where recorded audio comes from: −1 the audio input, else a resample of that insert (0 = the master). Ticks Audio with it.
 *  Not kept for the next start: a forgotten resample would record no microphone. */
export async function setRecSource(id: number) {
  try {
    setTransport(await be().transportSet({ recSource: id, recAudio: true }));
    saveRecFilter();
    say(t('d.act.recFilter', { what: recFilterName() }));
  } catch (e) { say(t('d.act.err', { err: String(e) })); }
}
/** The recording filter's automation: control tweaks during playback become envelope points. */
export async function setRecAutomation(on: boolean) {
  if (!on && !S.transport.recAudio && !S.transport.recNotes) return say(t('d.act.recFilterLast'));
  try { setTransport(await be().transportSet({ recAutomation: on })); saveRecFilter(); say(t('d.act.recFilter', { what: recFilterName() })); }
  catch (e) { say(t('d.act.err', { err: String(e) })); }
}
/** Automation capture keeps writing the held value after release, until the transport stops. */
export async function setRecAutoLatch(on: boolean) {
  try { setTransport(await be().transportSet({ recAutoLatch: on })); saveRecFilter(); say(t(on ? 'd.act.recLatchOn' : 'd.act.recLatchOff')); }
  catch (e) { say(t('d.act.err', { err: String(e) })); }
}
const BALANCE_KEY = 'wave.singerBalance';
/** The singer's own mix (−1 only the beat .. 1 only the voice), kept on this computer. */
export async function setBalance(balance: number) {
  setTransport({ balance });
  try { localStorage.setItem(BALANCE_KEY, String(balance)); } catch { /* private window */ }
  try { await be().transportSet({ balance }); } catch (e) { say(t('d.act.err', { err: String(e) })); }
}
const saveRecFilter = () => {
  const tr = S.transport;
  try { localStorage.setItem(REC_FILTER_KEY, JSON.stringify({ audio: tr.recAudio, notes: tr.recNotes, quantize: tr.recQuantize, automation: tr.recAutomation, latch: tr.recAutoLatch })); } catch { /* private window */ }
};
/** Input quantize of recorded notes (FL's snap while recording): beats, 0 = as played. */
export const REC_QUANTIZE = [
  { beats: 0, label: 'd.act.q.off' as const }, { beats: 0.25, label: 'd.act.q.step' as const }, { beats: 0.5, label: 'd.act.q.eighth' as const }, { beats: 1, label: 'd.act.q.beat' as const },
];
export async function setRecQuantize(beats: number) {
  try {
    setTransport(await be().transportSet({ recQuantize: beats }));
    saveRecFilter();
    const q = REC_QUANTIZE.find(x => x.beats === beats);
    say(t('d.act.recQuantize', { q: q ? t(q.label) : String(beats) }));
  } catch (e) { say(t('d.act.err', { err: String(e) })); }
}
/** At start-up: the filter last chosen on this computer. */
export async function restoreRecFilter() {
  let bal = 0;
  try { bal = Number(localStorage.getItem(BALANCE_KEY)) || 0; } catch { /* none */ }
  if (bal >= -1 && bal <= 1 && bal !== 0) await setBalance(bal);
  let v: { audio?: unknown; notes?: unknown; quantize?: unknown; automation?: unknown; latch?: unknown } | null = null;
  try { v = JSON.parse(localStorage.getItem(REC_FILTER_KEY) ?? 'null'); } catch { /* none or unreadable */ }
  const au = typeof v?.automation === 'boolean' ? v.automation : S.transport.recAutomation;
  if (!v || typeof v.audio !== 'boolean' || typeof v.notes !== 'boolean' || !(v.audio || v.notes || au)) return;
  const q = REC_QUANTIZE.some(x => x.beats === v!.quantize) ? v.quantize as number : 0;
  const latch = typeof v.latch === 'boolean' ? v.latch : S.transport.recAutoLatch;
  if (v.audio === S.transport.recAudio && v.notes === S.transport.recNotes && q === S.transport.recQuantize && au === S.transport.recAutomation && latch === S.transport.recAutoLatch) return;
  try { setTransport(await be().transportSet({ recAudio: v.audio, recNotes: v.notes, recQuantize: q, recAutomation: au, recAutoLatch: latch })); } catch (e) { console.warn(e); }
}
/** "audio and notes", "automation only", "+ automation": what Record captures. */
export function recFilterName() {
  const a = S.transport.recAudio, n = S.transport.recNotes;
  const base = resampling() ? t('d.act.recWhat.resample', { name: resampleName(S.transport.recSource) }) : a && n ? t('d.act.recWhat.both') : a ? t('d.act.recWhat.audio') : n ? t('d.act.recWhat.notes') : t('d.act.recWhat.none');
  return S.transport.recAutomation ? base + t('d.act.recWhat.autoSuffix') : base;
}

export function toggleMonitor() {
  const on = !S.transport.monitor;
  void setTransportFlag('monitor', on);
  say(t(on ? 'd.act.mon.on' : 'd.act.mon.off'));
}

// ---------- history / project ----------
export async function undo() { if (!S.canUndo) return say(t('d.act.noUndo')); flushNotebook(); endWheelGestures(); acceptReply(await enqueue(() => be().undo())); say(t('d.act.undone')); }
export async function redo() { if (!S.canRedo) return say(t('d.act.noRedo')); flushNotebook(); endWheelGestures(); acceptReply(await enqueue(() => be().redo())); say(t('d.act.redone')); }
/** Ask about unsaved changes; false = the user cancelled (or the save failed). */
export async function guardUnsaved(what: string): Promise<boolean> {
  if (U.openingProject) { say(t('d.act.guard.opening')); return false; }
  flushNotebook();
  const a = await confirmUnsaved(what);
  if (a === 'busy') { say(t('d.act.guard.busy')); return false; }
  if (a === 'cancel') return false;
  if (a === 'save') return projectSave(false);
  // a song that was never saved is kept as a draft even after "Don't save": nothing recorded is lost by one click
  if (S.dirty && !S.path) {
    try { await enqueue(() => be().draftKeep()); }
    catch (e) { say(t('d.act.savefail', { err: String(e) })); return false; }
  }
  return true;
}
/** A new empty project, or with `demo` the built-in demo project (asks about unsaved changes first). */
export async function projectNew(demo: boolean | 'obsidian' = false): Promise<boolean> {
  endWheelGestures();
  if (U.openingProject || inGesture()) { say(t('d.act.guard.busy')); return false; }
  if (!(await guardUnsaved(t(demo ? 'd.act.guard.demo' : 'd.act.guard.new')))) return false;
  try {
    acceptReply(await enqueue(() => be().projectNew(demo)));
    afterProjectLoad();
    await refreshRecent();
    if (demo) setPatMode(false);
    else if (!S.project.clips.length) openRack();
    say(demo ? t('d.act.demoproj', { song: demo === 'obsidian' ? 'OBSIDIAN 2093 · 136 BPM · D#m' : 'Night Tram · 91 BPM · Em' }) : t('d.act.newproj'));
    return true;
  } catch (e) { say(t('d.act.newfail', { err: String(e) })); return false; }
}

/** File → New song sketch / the welcome dialog's starter: a fresh project filled by the
 *  Song Starter's genre recipes (`state/starter.ts`). A new empty project first (the
 *  same guard and draft handling as `projectNew`), then the recipe's recorded one-shots
 *  are imported as sources (`importAudio`, like every sample import — sources are not
 *  undoable state), and the sketch lands as the first undo step: undo takes the whole
 *  sketch back, redo brings it back. Single-flight across reset, import and commit: a
 *  second Create during the awaits cannot stack a second sketch onto the project the
 *  first one is building for. And the sketch lands only on the project it was built
 *  for: a project identity captured from the fresh project is re-checked after every
 *  await and in the commit guard, because a project opened mid-flow replaces the
 *  revision (possibly with the same number) — revision is not identity. */
let starterRunning = false;
/** Imports a style's library files (melodic lanes and its kit) through the mutating queue
 *  — the engine's import commits onto whatever project is live when the decode finishes,
 *  so an open must wait for the samples, not race them — and maps the new source ids onto
 *  the lanes. Null (and a notice) when an import failed. */
export async function importStarterFiles(id: StarterId, files = styleFiles(id)): Promise<StarterSources | null> {
  if (!files.length) return {};
  const r = await enqueue(() => be().importAudio({ paths: files.map(libPath), step: false }));
  if (r.errors.length) { say(t('d.starter.importFail', { err: r.errors[0]?.error ?? '?' })); return null; }
  await resync(); // the source ids the ops name must be in the store too
  return starterSources(id, files, r.sourceIds);
}
export async function starterCreate(id: StarterId, seed: number): Promise<boolean> {
  endWheelGestures();
  if (starterRunning || U.openingProject || inGesture()) { say(t('d.act.guard.busy')); return false; }
  starterRunning = true; // set before the first await: a second Create must not slip in
  try {
    if (!(await guardUnsaved(t('d.act.guard.new')))) return false;
    acceptReply(await enqueue(() => be().projectNew(false)));
    afterProjectLoad();
    const mine = projectInstanceId(); // this fresh project, not whatever opens next
    await refreshRecent();
    const files = styleFiles(id);
    if (projectInstanceId() !== mine) return false; // an open during refreshRecent
    const src = await importStarterFiles(id, files);
    if (!src) return false;
    if (projectInstanceId() !== mine) return false; // an open during the import: it never gets the sketch
    const projRev = S.revision;
    const ops = starterOps(S.project, id, seed, src);
    if (!await commit(ops, t('d.starter.created'), { guard: () => projectInstanceId() === mine && S.revision === projRev, ifRevision: projectRevision() })) return false;
    setPatMode(false); // the sketch is an arrangement: show the playlist, not the rack
    say(t('d.starter.createdSay', { name: t(`d.starter.${id}`), bpm: starterStyle(id).bpm }));
    return true;
  } catch (e) { say(t('d.act.newfail', { err: String(e) })); return false; }
  finally { starterRunning = false; }
}
/** `withoutPlugins`: the project's plugins stay unloaded, each slot offering Load anyway (a
 *  project that closed StinStudio while it was opening). */
export async function projectOpen(path?: string, draftId?: string, withoutPlugins = false) {
  if (path && samePath(path, S.path)) return;
  endWheelGestures();
  flushNotebook();
  await enqueue(() => Promise.resolve());
  if (U.openingProject || inGesture()) { say(t('d.act.guard.busy.open')); return; }
  const revision = projectRevision();
  const answer = await confirmUnsaved(t('d.act.guard.open'));
  if (answer === 'busy') { say(t('d.act.guard.busy.open')); return; }
  if (answer === 'cancel' || U.openingProject) return;
  if (inGesture()) { say(t('d.act.guard.busy.open')); return; }
  setU('openingProject', true);
  try {
    if (answer === 'save' && !(await projectSave(false))) return;
    if (answer === 'save' && S.dirty) { say(t('d.act.guard.busy.open')); return; }
    const approvedRevision = answer === 'save' ? projectRevision() : revision;
    const r = await enqueue(() => be().projectOpen(path, approvedRevision, draftId, withoutPlugins || undefined));
    if (r.cancelled) return;
    acceptReply(r.state); afterProjectLoad();
    const openedPath = S.path ?? t('d.ui.unnamed');
    say(r.warnings.length ? t('d.act.openedwarn', { path: openedPath, n: r.warnings.length, first: r.warnings[0] }) : t('d.act.opened', { path: openedPath }));
    offerRelink();
  } catch (e) { say(t('d.act.openfail', { err: String(e) })); }
  finally { setU('openingProject', false); void refreshRecent(); }
}
/** A project just loaded with audio files missing: show them with the ways to find them. */
export function offerRelink() {
  if (Object.keys(S.missing).length) setU('missingOpen', true);
}
/** File → New from template: a fresh unnamed project with the template's content (asks about
 *  unsaved changes first; the outgoing unnamed sketch is kept as a draft, like a new project).
 *  The open carries the revision the user approved — captured before the unsaved-changes
 *  prompt, recaptured only after a save — so an edit that lands while the dialog is open
 *  refuses the open instead of replacing a project the user has not seen. */
export async function templateNew(name: string): Promise<boolean> {
  endWheelGestures();
  flushNotebook();
  await enqueue(() => Promise.resolve());
  if (U.openingProject || inGesture()) { say(t('d.act.guard.busy')); return false; }
  const revision = projectRevision(); // before the prompt: a mid-prompt edit must not ride along
  const answer = await confirmUnsaved(t('d.act.guard.new'));
  if (answer === 'busy') { say(t('d.act.guard.busy')); return false; }
  if (answer === 'cancel' || U.openingProject) return false;
  if (inGesture()) { say(t('d.act.guard.busy')); return false; }
  setU('openingProject', true);
  try {
    if (answer === 'save' && !(await projectSave(false))) return false;
    if (answer === 'save' && S.dirty) { say(t('d.act.guard.busy')); return false; }
    const approvedRevision = answer === 'save' ? projectRevision() : revision;
    acceptReply(await enqueue(() => be().templateOpen(name, approvedRevision)));
    afterProjectLoad();
    await refreshRecent();
    offerRelink();
    say(t('d.act.tplnew', { name }));
    return true;
  } catch (e) { say(t('d.act.newfail', { err: String(e) })); return false; }
  finally { setU('openingProject', false); }
}
/** File → Save as template…: keep the whole project under a name (an existing one of that name is replaced). */
export async function templateSave(name: string): Promise<boolean> {
  try {
    await enqueue(() => be().templateSave(name));
    await refreshRecent();
    say(t('d.act.tplsaved', { name }));
    return true;
  } catch (e) { say(t('d.act.savefail', { err: String(e) })); return false; }
}
/** File → Import MIDI: pick a .mid (unless given) and show its parts; a new pattern goes at `beat`. */
export async function midiImport(opts: { path?: string; beat?: number; track?: number; into?: { pattern: Id; ch: Id } } = {}) {
  try {
    const path = opts.path ?? (await be().pickMidiFile());
    if (path) setU('midiWin', { path, beat: opts.beat ?? U.start, track: opts.track, into: opts.into });
  } catch (e) { say(t('d.midi.fail', { err: String(e) })); }
}
/** Writes the song (pattern clips as placed on the Playlist), one pattern, or one channel of a
 *  pattern (the Piano roll's export) as a .mid file. */
export async function midiExport(pattern?: Id, channel?: Id) {
  const pat = pattern != null ? S.project.patterns.find(p => p.id === pattern) : undefined;
  const chan = channel != null ? S.project.channels?.find(c => c.id === channel) : undefined;
  const base = ((pat && chan ? `${pat.name} - ${chan.name}` : pat?.name) ??(S.path?.split(/[\\/]/).pop()?.replace(/\.(stinstudio|synkopa|wave)$/i, '') || 'StinStudio')).replace(/[<>:"/\\|?*]+/g, '_');
  try {
    const out = await be().pickMidiSave(base + '.mid');
    if (!out) return;
    await enqueue(() => Promise.resolve());
    const r = await be().midiExport(channel != null ? { out, pattern, channel } : { out, pattern });
    say(t('d.midi.exported', { path: r.out, n: r.notes, tracks: r.tracks }));
  } catch (e) { say(t('d.midi.fail', { err: String(e) })); }
}
/** File → Import MusicXML: pick a score (unless given) and show its parts; a new pattern goes at `beat`. */
export async function musicxmlImport(opts: { path?: string; beat?: number; track?: number; into?: { pattern: Id; ch: Id } } = {}) {
  try {
    const path = opts.path ?? (await be().pickMusicXmlFile());
    if (path) setU('musicxmlWin', { path, beat: opts.beat ?? U.start, track: opts.track, into: opts.into });
  } catch (e) { say(t('d.xml.fail', { err: String(e) })); }
}
/** Writes one pattern (the Piano roll's export) as a .musicxml score the notation apps open.
 *  The engine exports one pattern only (the full-score export comes later). */
export async function musicxmlExport(pattern: Id) {
  const pat = pattern != null ? S.project.patterns.find(p => p.id === pattern) : undefined;
  const base = (pat?.name ?? (S.path?.split(/[\\/]/).pop()?.replace(/\.(stinstudio|synkopa|wave)$/i, '') || 'StinStudio')).replace(/[<>:"/\\|?*]+/g, '_');
  try {
    const out = await be().pickMusicXmlSave(base + '.musicxml');
    if (!out) return;
    await enqueue(() => Promise.resolve());
    const r = await be().musicxmlExport({ out, pattern });
    say(t('d.xml.exported', { path: r.out, n: r.notes, measures: r.measures })
      + (r.dropped ? ' · ' + t('d.xml.dropped', { n: r.dropped }) : '')
      + (r.quantized ? ' · ' + t('d.xml.quantized', { n: r.quantized }) : ''));
  } catch (e) { say(t('d.xml.fail', { err: String(e) })); }
}
export async function projectSave(saveAs = false, version = false): Promise<boolean> {
  flushNotebook();
  const from = S.path ?? null, fromId = projectInstanceId();
  try {
    const r = await enqueue(() => be().projectSave(saveAs, version));
    if (r.cancelled) return false; // the save dialog was dismissed: nothing was written
    if (r.path) { rememberProjView(r.path); projectSavedTo(from, r.path); coverSavedTo(fromId, r.path); }
    say(t('d.act.saved', { path: r.path })); void refreshRecent(); await resync(); return true;
  } catch (e) { say(t('d.act.savefail', { err: String(e) })); return false; }
}
export async function projectExportZip() {
  if (U.projectZipBusy || U.openingProject) return;
  flushNotebook();
  endWheelGestures();
  setU('projectZipBusy', true);
  try {
    const revision = await enqueue(async () => projectRevision());
    say(t('d.act.zipWorking'));
    const result = await be().projectExportZip(revision);
    if (result.cancelled) say(t('d.act.exportcancel'));
    else say(t('d.act.zipDone', { path: result.path }));
  } catch (e) {
    say(t('d.act.zipFailed', { err: String(e) }));
  } finally {
    setU('projectZipBusy', false);
  }
}
/** Autosave tick for a project without a file: keeps its crash-recovery copy current. */
export async function recoveryTick() {
  try { await enqueue(() => be().recoveryWrite()); } catch (e) { console.warn('[wave] recovery copy:', e); }
}
/**
 * Startup: offer back the unsaved projects a StinStudio that crashed or was killed left behind,
 * newest first. "Not now" keeps them for the next start; one restore ends the round.
 * Also runs after a launch that opened a file (Explorer double-click): the question names
 * that project, and its unsaved edits go through the usual Save / Discard / Cancel.
 */
export async function offerRecovery() {
  let list: RecoveredProject[];
  try { list = await be().recoveryList(); } catch { return; }
  for (const r of list) {
    const a = await confirmRecover(r.savedMs, S.path, r.project ?? null);
    if (a === 'later') return;
    if (a === 'discard') { await be().recoveryDiscard(r.id).catch(e => say(t('d.act.err', { err: String(e) }))); continue; }
    if (!(await guardUnsaved(t('d.act.guard.open')))) return;
    try {
      const res = await enqueue(() => be().recoveryRestore(r.id));
      acceptReply(res.state); afterProjectLoad();
      void refreshRecent();
      say(res.warnings.length ? t('d.act.openedwarn', { path: r.project ?? t('d.ui.unnamed'), n: res.warnings.length, first: res.warnings[0] })
        : r.project ? t('d.act.recoveredNamed', { name: r.project.split(/[\\/]/).pop()! }) : t('d.act.recovered'));
      offerRelink();
    } catch (e) { say(t('d.act.recoverfail', { err: String(e) })); }
    return;
  }
}
/** Window close: ask about unsaved changes, then really close. */
export async function closeWindowGuarded(): Promise<boolean> {
  return guardUnsaved(t('d.act.guard.close'));
}
/** Escape on the export dialog: abort an in-flight bounce, otherwise close. */
export function cancelExportOrClose() {
  if (!U.exportOpen) return;
  if (U.exportBusy) {
    void be().exportCancel().catch(() => {});
    say(t('d.act.exportcancel'));
  }
  setU({ exportOpen: false, exportBusy: false });
}
/** Escape on the video export dialog: abort an in-flight render, otherwise close. */
export function cancelVideoExportOrClose() {
  if (!U.videoExportOpen) return;
  if (U.videoExportBusy) {
    void be().exportCancel().catch(() => {});
    say(t('d.act.exportcancel'));
  }
  setU({ videoExportOpen: false, videoExportBusy: false });
}
const PROJ_VIEWS_KEY = 'wave.projViews';
function loadProjViews() { try { return parseViews(localStorage.getItem(PROJ_VIEWS_KEY)); } catch { return []; } }
/** Remember where the user is in the project just saved at `path` (see lib/projView.ts). */
function rememberProjView(path: string) {
  try { localStorage.setItem(PROJ_VIEWS_KEY, JSON.stringify(rememberView(loadProjViews(), path, { pat: U.pat, selCh: U.selCh, start: U.start }))); } catch { /* private window */ }
}
export function afterProjectLoad() {
  recStarts = false;
  clearPeaks();
  forgetAuditioned();
  newProjectIdentity();
  // an armed learn belonged to the previous project. Its bindings got their pickup anchors
  // when the state landed (the engine's `replacedAt` moved, so `install` armed every one —
  // they are inert on the audio thread until then)
  batch(() => {
    // back where this project was last saved (FL): its pattern, channel and start marker; else the first ones
    const v = viewFor(loadProjViews(), S.path, S.project, TOTAL);
    setU({ sel: [], timeSel: null, chSel: [], srcSel: [], plugs: [], editor: null, start: v.start, menu: null, mixMulti: [] });
    const m = S.project.inserts[1] ?? S.project.inserts[0];
    if (m) setU({ mixSel: m.id, fxSel: m.fx[0]?.id ?? null });
    setU({ cur: v.pat != null ? { kind: 'pat', ref: v.pat, clipId: null } : null, pat: v.pat, selCh: v.selCh });
  });
}

// ---------- tempo / loop ----------
export const snapUnit = (alt = false) => (alt || U.alt ? 0 : snapRes(U.snap, U.bw));
export function setLoop(loop: { a: number; b: number } | null, label = t('d.act.loop')) {
  commit([{ op: 'setLoop', loop }], label);
}

// ---------- selection & clips ----------
/** Detached in paint order. Clipboard contents must survive later edits to the source. */
function selClips(ids: readonly Id[] = U.sel): Clip[] {
  const selected = new Set(ids);
  return rawOf(S.project).clips.filter(c => selected.has(c.id)).map(copyClip);
}
let clipboard: Clip[] = [];
/** Where Ctrl+V puts the next copy: right after the copied block, then after each paste (chains like the piano roll). */
let pasteAt: number | null = null;
/** Clips another running copy of the app copied: the next paste brings them into this song. */
let handedOver: ClipsClip | null = null;
takeClips('clips', c => { handedOver = c; });
/** The ops that put copied clips: their notes are their own, or the originals' when `linked`. */
function putCopies(copies: Clip[], linked = false): Op[] {
  if (linked) return [{ op: 'putClips', clips: copies }];
  const own = ownCopies(rawOf(S.project), copies, allocId);
  return [...own.before, { op: 'putClips', clips: own.clips }];
}
export const hasClipboard = () => clipboard.length > 0 || handedOver != null;

/** Delete / Backspace with envelope points selected: they go (one undo step; one point always stays). */
export function deleteAutoPoints() {
  const s = U.autoSel; if (!s) return;
  const c = S.project.clips.find(x => x.id === s.clip), a = c && S.project.automations?.find(x => x.id === c.ref);
  if (!a) { setU('autoSel', null); return; }
  const pts = deletePoints(plain(a.points), new Set(s.idx));
  if (!pts) { say(t('a.pl.autoMinPoint')); return; }
  commit([{ op: 'putAutomation', automation: { ...plain(a), points: pts } }], t('a.pl.deletePoint'));
  setU('autoSel', null);
  say(t('a.pl.pointsDeleted', { n: s.idx.length }));
}
export function delIds(ids: Id[]) {
  if (!ids.length) return;
  commit([{ op: 'removeClips', ids: [...ids] }], t('d.act.op.delclips'));
  const s = new Set(ids);
  setU('sel', U.sel.filter(x => !s.has(x)));
}
/** Copies the selection right after itself. `linked`: pattern clips play the same notes as the originals. */
export function duplicate(linked = false) {
  const cs = selClips(); if (!cs.length) return;
  const span = duplicateSpan(cs, snapUnit());
  if (clipBounds(cs).end + span > TOTAL) return say(t('d.act.nospace'));
  const copies = regroupCopies(cs.map(c => ({ ...c, id: allocId(), start: c.start + span })), allocId);
  commit(putCopies(copies, linked), t('d.act.op.dup'));
  setU('sel', copies.map(c => c.id));
  say(t('d.act.duplicated', { n: copies.length }));
}
export function copy() { const cs = selClips(); if (!cs.length) return; forgetTime(); clipboard = cs; pasteAt = clipBounds(cs).end; handedOver = null; shareClip(clipsClip(rawOf(S.project), cs)); say(t('d.act.copied', { n: cs.length })); }
export function cut() { copy(); delIds(U.sel); }
export function paste(at?: { beat: number; track: number }) {
  whenLooked(() => { if (handedOver) void pasteHandedOver(handedOver, at); else pasteHere(at); });
}
function pasteHere(at?: { beat: number; track: number }) {
  if (!clipboard.length) return;
  const beat = at ? at.beat : pasteAt ?? U.start;
  const copies = regroupCopies(pasteClips(clipboard, beat, at ? at.track : null, S.project.tracks.length, allocId), allocId);
  if (!at) pasteAt = clipBounds(copies).end;
  commit(putCopies(copies), t('d.act.op.paste'));
  setU('sel', copies.map(c => c.id));
  say(t('d.act.pasted', { n: copies.length, pos: fmtPos(beat, sigs()) }));
}
let bringing = false;
/** Pastes another song's clips: audio files this song lacks are imported (the paste is the undo step), then its
 *  patterns, takes and missing channels come along with the clips. The engine checks it all before it shows; from
 *  then on Ctrl+V repeats the clips as they are here. */
async function pasteHandedOver(from: ClipsClip, at?: { beat: number; track: number }) {
  if (bringing) return; // a second Ctrl+V while the files load
  bringing = true;
  const project = projectInstanceId(), beat = at ? at.beat : U.start;
  try {
    const files = missingSources(S.project, from).filter(s => localAudio(s.path));
    const got = new Map<Id, Id>();
    for (const s of files) {
      const id = (await enqueue(() => be().importAudio({ paths: [s.path], step: false }))).sourceIds[0];
      if (id != null) got.set(s.id, id);
    }
    if (files.length) await resync();
    // another project was opened, or something else copied, meanwhile
    if (project !== projectInstanceId() || handedOver !== from) return;
    for (const s of from.sources) { const id = got.has(s.id) ? null : sameSource(S.project, s); if (id != null) got.set(s.id, id); }
    const cat = S.catalog?.synth, p = rawOf(S.project);
    if (!cat) return;
    const plan = planClips(p, from, got, allocId, c => ({ ...newSynthChannel(cat, allocId(), null, c.color), name: c.name || 'Synth' }), made => addChannelOps(made));
    if (!plan.clips.length) { say(t('d.act.pasteLost', { n: plan.lost })); return; }
    const copies = regroupCopies(pasteClips(plan.clips, beat, at ? at.track : null, p.tracks.length, allocId), allocId);
    await enqueue(() => be().applyOps([...plan.ops, { op: 'putClips', clips: copies }], { label: t('d.act.op.paste') }));
    await resync();
    if (handedOver === from) { handedOver = null; clipboard = copies; pasteAt = clipBounds(copies).end; }
    setU('sel', copies.map(c => c.id));
    say([t('d.act.pasted', { n: copies.length, pos: fmtPos(beat, sigs()) }),
      ...(plan.lost ? [t('d.act.pasteLost', { n: plan.lost })] : []), ...(plan.made.length ? [t('d.act.pasteMade', { names: plan.made.join(', ') })] : [])].join(' · '));
  } catch (e) { void resync(e); } finally { bringing = false; }
}
/** Playlist resize mode: trim ↔ stretch (Shift+M, the switch in the playlist's corner). */
export function toggleStretchMode() {
  setU('stretchMode', !U.stretchMode);
  say(t(U.stretchMode ? 'a.pl.stretchOn' : 'a.pl.stretchOff'));
}
/** How the selected audio clips (or `c`) stretch: keeping pitch, or resampled (speed and pitch together). */
export function setStretchMethod(c: Clip, resample: boolean) {
  const ids = U.sel.includes(c.id) ? U.sel : [c.id];
  const cs = selClips(ids).filter(x => x.kind === 'audio' && !!x.resample !== resample);
  if (!cs.length) return;
  commit([{ op: 'putClips', clips: cs.map(x => ({ ...x, resample })) }], t(resample ? 'a.pl.resampleOp' : 'a.pl.keepPitchOp'));
}
/** The warp type of the selected audio clips (or `c`); a clip that was resampled keeps its pitch from now on. */
export function setStretchMode(c: Clip, mode: StretchMode) {
  const ids = U.sel.includes(c.id) ? U.sel : [c.id];
  const cs = selClips(ids).filter(x => x.kind === 'audio' && ((x.stretchMode ?? 'smooth') !== mode || x.resample));
  if (!cs.length) return;
  const label = t('b.sm.wt.op', { type: t(stretchMode(mode).label) });
  commit([{ op: 'putClips', clips: cs.map(x => ({ ...x, resample: false, stretchMode: mode })) }], label);
  say(label);
}
export function toggleMuteSel() {
  const cs = selClips(); if (!cs.length) return;
  commit(muteOps(cs, !cs.every(c => c.muted)), t('d.act.op.muteclips'));
}
export function nudge(db: number, dt: number) {
  const cs = selClips(); if (!cs.length) return;
  const [d, dtr] = clampMove(cs, db, dt, S.project.tracks.length);
  if (!d && !dtr) return;
  commit([{ op: 'putClips', clips: moveClips(cs, d, dtr) }], t('d.act.op.move'));
}
/** Split clip `id` at beat `b`; with `withSel`, when it is part of the selection, every selected clip that crosses `b` (one undo step). */
export function sliceAt(id: Id, b: number, withSel = true) {
  const ids = withSel && U.sel.includes(id) ? U.sel : [id];
  const own = ownPieces(rawOf(S.project), selClips(ids).flatMap(c => sliceClip(c, b, allocId()) ?? []), allocId), r = own.clips;
  if (!r.length) return r;
  commit([...own.before, { op: 'putClips', clips: r }], t('d.act.op.split'));
  say(t('d.act.cut', { pos: fmtPos(b, sigs()) }));
  return r;
}
export function selectAll() { setU('sel', rawOf(S.project).clips.map(c => c.id)); }
/** Group the selected clips (FL: Shift+G): a click on one then selects them all (one undo step). */
export function groupSel() {
  const op = groupOps(rawOf(S.project).clips, U.sel, allocId);
  if (!op) { say(t('a.pl.groupNeedTwo')); return; }
  commit([op], t('a.pl.groupClipsOp'));
  setU('sel', (op as { clips: Clip[] }).clips.map(c => c.id));
  say(t('a.pl.grouped', { n: (op as { clips: Clip[] }).clips.length }));
}
/** Ungroup (FL: Alt+G): the groups of the selected clips (or of `ids`) dissolve; the clips stay selected. */
export function ungroupSel(ids: readonly Id[] = U.sel) {
  const op = ungroupOps(rawOf(S.project).clips, ids);
  if (!op) { say(t('a.pl.notGrouped')); return; }
  commit([op], t('a.pl.ungroupClipsOp'));
  say(t('a.pl.ungrouped', { n: (op as { clips: Clip[] }).clips.length }));
}
/** The selection a press on clip `id` makes: the clip with the rest of its group. */
export const clipWithGroup = (id: Id) => withGroups([id], rawOf(S.project).clips);
/** Bakes a pattern clip's lyrics into a sung vocal clip (DiffSinger): the phrase renders
 *  offline and the clip swaps `pattern → audio`; the pattern (notes + lyrics) stays, so the
 *  clip can be edited and re-baked from a duplicate any time. Slow: seconds of CPU. */
export async function bakeVoice(clipId: Id, bank?: string) {
  const c = S.project.clips.find(x => x.id === clipId);
  if (!c || c.kind !== 'pat') return;
  try {
    // several installed banks need a choice the menu cannot make: name them,
    // so the user installs one default or asks for a selector
    if (bank == null) {
      const banks = (await be().voiceBanks()).banks;
      if (banks.length > 1) {
        say(t('d.act.voicePick', { banks: banks.map(b => b.name).join(', ') }));
        return;
      }
    }
    // the revision is read when the queued render STARTS, not at click time:
    // a note edit still queued ahead of the bake belongs to the user too, and
    // the guard must see the project it produces
    const r = await enqueue(() => be().renderVoice({ clipId, bank, ifRevision: S.revision }));
    await resync();
    setU('sel', [r.clipId]);
    say(t('d.act.voiceBaked', { bank: r.bank }) + (r.warnings.length ? ` — ${r.warnings.join(' · ')}` : ''));
  } catch (e) {
    const msg = String((e as Error)?.message ?? e);
    say(t('d.act.voiceBakeFailed', { err: msg }));
    void resync();
  }
}

/** How many of the selected clips are pattern clips: "Merge pattern clips" needs two. */
export function selPatClipCount(): number {
  const sel = new Set(U.sel);
  return S.project.clips.filter(c => sel.has(c.id) && c.kind === 'pat').length;
}
/**
 * FL's "Merge selected clips" (Ctrl+G) for pattern clips: the selected pattern clips become one clip of
 * a new pattern at the earliest start on the topmost track, playing the same notes (one undo step).
 * The original patterns stay in the pattern list; other selected clips are left as they are.
 */
export function mergePatternClips() {
  const plan = planMergePatternClips(rawOf(S.project), [...U.sel], p => t('a.pl.mergeName', { name: p.name }), allocId);
  if (typeof plan === 'string') {
    say(plan === 'fewClips' ? t('a.pl.mergeNeedTwo') : plan === 'empty' ? t('a.pl.mergeEmpty') : plan === 'tracksDiffer' ? t('a.pl.mergeTracksDiffer') : t('a.pl.mergeTooMany', { n: MAX_LOOP_NOTES }));
    return;
  }
  commit(plan.ops, t('a.pl.merge'));
  const keep = new Set(plan.merged);
  setU({ sel: [...U.sel.filter(id => !keep.has(id)), plan.clip.id], cur: { kind: 'pat', ref: plan.pattern.id, clipId: null } });
  say(t('a.pl.mergedSay', { n: plan.merged.length, name: plan.pattern.name }));
}
export function makeUnique(clip: Clip) {
  if (clip.kind === 'audio') return void makeUniqueAudio(clip);
  const p = S.project.patterns.find(x => x.id === clip.ref); if (!p) return;
  const baseName = p.name.replace(/ #\d+$/, '');
  const count = S.project.patterns.filter(x => x.name.startsWith(baseName)).length;
  const np = { ...copyPattern(rawOf(p)), id: allocId(), name: baseName + ' #' + (count + 1) };
  commit([{ op: 'putPattern', pattern: np }, { op: 'putClips', clips: [{ ...plain(clip), ref: np.id }] }], 'Make unique');
  setU('cur', { kind: 'pat', ref: np.id, clipId: null });
  say(t('d.act.newpat', { name: np.name }));
}
/**
 * FL's "Make unique" for audio: the clip — with the selected clips of the same sample on its
 * track, when it is selected — gets its own copy of the sample on a new track right below,
 * playing where the old track does (no mixer insert is claimed). One undo step (`Backend.makeUnique`).
 */
async function makeUniqueAudio(clip: Clip) {
  const ids = U.sel.includes(clip.id)
    ? S.project.clips.filter(c => U.sel.includes(c.id) && c.kind === 'audio' && c.ref === clip.ref && c.track === clip.track).map(c => c.id)
    : [clip.id];
  endWheelGestures();
  try {
    // queued behind pending edits; then the new state, so the names below are the engine's
    const r = await enqueue(() => be().makeUnique(ids));
    await resync();
    setU({ sel: ids, cur: { kind: 'audio', ref: r.sourceId, clipId: null } });
    const name = S.project.sources.find(s => s.id === r.sourceId)?.name ?? '';
    say(t('d.act.madeUnique', { name }));
  } catch (e) {
    say(t('d.act.uniqueFail', { err: String(e) }));
    void resync();
  }
}
/**
 * FL's *Export in place*: the selected clips (or `clip` alone when it is not selected) rendered
 * into one audio clip on a new track right below them; the originals are muted. One undo step.
 */
export async function exportInPlace(clip?: Clip) {
  const ids = clip && !U.sel.includes(clip.id) ? [clip.id] : S.project.clips.filter(c => U.sel.includes(c.id) && c.kind !== 'auto').map(c => c.id);
  // nothing selected but a loop range drawn on the ruler: that time selection is what goes (FL)
  if (!ids.length && !clip && S.project.loop) return exportRangeInPlace();
  if (!ids.length) { say(t('d.act.inPlaceNone')); return; }
  return runInPlace(ids, undefined, t('d.act.inPlaceBusy', { n: ids.length }));
}
/** The selected clips that overlap the loop range, or with none selected everything that plays there. */
export function rangeInPlaceClips(): Clip[] {
  const l = S.project.loop; if (!l) return [];
  const anySolo = S.project.tracks.some(x => x.solo);
  const sel = S.project.clips.filter(c => U.sel.includes(c.id) && c.kind !== 'auto');
  const audible = (c: Clip) => { const tr = S.project.tracks[c.track]; return !c.muted && !!tr && !tr.muted && (!anySolo || tr.solo); };
  return (sel.length ? sel : S.project.clips.filter(c => c.kind !== 'auto' && audible(c)))
    .filter(c => c.start < l.b - 1e-6 && c.start + c.len > l.a + 1e-6);
}
/**
 * *Export in place* of the loop range drawn on the Playlist ruler (FL's time selection): what plays
 * inside it — the selected clips, or with none selected every audible clip — rendered to one audio
 * clip on a new track below; clips crossing the range's edges are split there and only their inside
 * part is muted. One undo step.
 */
export async function exportRangeInPlace() {
  const l = S.project.loop;
  if (!l) { say(t('d.act.inPlaceNoRange')); return; }
  const n = rangeInPlaceClips().length;
  if (!n) { say(t('d.act.inPlaceRangeEmpty')); return; }
  const ids = S.project.clips.filter(c => U.sel.includes(c.id) && c.kind !== 'auto').map(c => c.id);
  return runInPlace(ids, [l.a, l.b], t('d.act.inPlaceRangeBusy', { n, from: fmtPos(l.a, sigs()), to: fmtPos(l.b, sigs()) }));
}
async function runInPlace(ids: Id[], range: [number, number] | undefined, busy: string) {
  endWheelGestures();
  say(busy);
  try {
    const r = await enqueue(() => be().exportInPlace(ids, range));
    if ('cancelled' in r) { say(t('d.act.inPlaceCancelled')); return; }
    await resync();
    setU({ sel: [r.clipId], cur: { kind: 'audio', ref: r.sourceId, clipId: null } });
    say(t('d.act.inPlaceDone', { name: S.project.sources.find(s => s.id === r.sourceId)?.name ?? '' }));
  } catch (e) {
    say(t('d.act.inPlaceFail', { err: String(e) }));
    void resync();
  }
}
/**
 * FL's *Consolidate this track* (freezing): what plays on track `i` rendered to one audio clip on a new track right
 * below (from the track's first clip, or from bar 1 with `fromSongStart`); its clips are muted and the channels only
 * they played are frozen, so a heavy plugin stops costing CPU. One undo step; *Unfreeze* brings it all back.
 */
export async function consolidateTrack(i: number, fromSongStart = false) {
  const tr = S.project.tracks[i]; if (!tr) return;
  const n = consolidateClips(S.project, i).length;
  if (!n) { say(t('d.act.consNone', { name: tr.name })); return; }
  endWheelGestures();
  // the render runs off the UI thread: a notice shows its progress with a Cancel button
  const busy = t('d.act.consBusy', { name: tr.name, n });
  const cancel = [{ label: t('a.pl.cancel'), act: () => void be().exportCancel() }];
  const show = (frac: number) => notify(busy + ' ' + Math.round(frac * 100) + '%', cancel, 120_000);
  show(0);
  const off = await be().on('consolidate-progress', ({ frac }) => show(frac));
  try {
    const r = await enqueue(() => be().consolidateTrack(i, fromSongStart));
    off(); dismissNotice();
    if ('cancelled' in r) { say(t('d.act.consCancelled')); return; }
    await resync();
    setU({ sel: [r.clipId], cur: { kind: 'audio', ref: r.sourceId, clipId: null } });
    say(t(r.frozen.length ? 'd.act.consDoneFrozen' : 'd.act.consDone', { name: tr.name, n: r.frozen.length }));
  } catch (e) {
    off(); dismissNotice();
    say(t('d.act.consFail', { err: String(e) }));
    void resync();
  }
}
/** *Unfreeze* of a consolidated track (`i`: it, or the track it was made from): see `lib/consolidate.ts`. */
export async function unfreezeTrack(i: number) {
  const k = consolidatedTrack(S.project, i); if (k === null) return;
  const name = S.project.tracks[k].name;
  endWheelGestures();
  try {
    await enqueue(() => be().unfreezeTrack(i));
    await resync();
    say(t('d.act.unfreezeDone', { name }));
  } catch (e) {
    say(t('d.act.unfreezeFail', { err: String(e) }));
    void resync();
  }
}
export function setSrcProp(clip: Clip, patch: { name?: string; color?: string }) {
  if (clip.kind === 'auto') {
    const a = S.project.automations?.find(x => x.id === clip.ref); if (a) commit([{ op: 'putAutomation', automation: { ...plain(a), ...patch } }], t('d.act.op.auto'));
  } else if (clip.kind === 'pat') {
    const p = S.project.patterns.find(x => x.id === clip.ref); if (p) commit([{ op: 'putPattern', pattern: { ...copyPattern(rawOf(p)), ...patch } }], 'Pattern');
  } else {
    const s = S.project.sources.find(x => x.id === clip.ref); if (s) commit([{ op: 'putSource', source: { ...plain(s), ...patch } }], t('d.act.op.source'));
  }
}

// ---------- tracks ----------
export function trackOp(i: number, patch: Partial<Track>): Op | null {
  const t = S.project.tracks[i]; if (!t) return null;
  return { op: 'putTrack', track: { ...plain(t), ...patch } };
}
export function setTrack(i: number, patch: Partial<Track>, label = t('d.act.track')) { const op = trackOp(i, patch); if (op) commit([op], label); }
export function armTrack(i: number) {
  if (!S.project.tracks[i]) return;
  const on = !S.project.tracks[i].arm, r = armOps(rawOf(S.project).tracks, i);
  void commit(r.ops, t('d.act.op.arm'));
  say(!on ? t('d.act.disarmed') : r.armed > 1 ? t('d.in.together', { n: r.armed }) : t('d.act.recon2', { name: S.project.tracks[i].name }));
}
/** Mute and solo are mutually exclusive per channel: turning one on clears the other (one undo step). */
export function toggleTrackMute(i: number) {
  const t = S.project.tracks[i]; if (!t) return;
  setTrack(i, t.muted ? { muted: false } : { muted: true, solo: false }, 'Mute');
}
/** Every track is heard again (one undo step). */
export function clearSolo() {
  const ops = S.project.tracks.map((x, j) => (x.solo ? trackOp(j, { solo: false }) : null)).filter((o): o is Op => !!o);
  if (ops.length) commit(ops, 'Solo');
}
/** Solo is exclusive (FL): soloing a track un-solos the others; Ctrl+click adds to the solo set. */
export function toggleTrackSolo(i: number, add = false) {
  const t = S.project.tracks[i]; if (!t) return;
  if (t.solo) { setTrack(i, { solo: false }, 'Solo'); return; }
  const ops = S.project.tracks.map((x, j) => j === i ? trackOp(j, { solo: true, muted: false }) : (!add && x.solo ? trackOp(j, { solo: false }) : null)).filter((o): o is Op => !!o);
  commit(ops, 'Solo');
}
/** The light of a group's first track speaks for the whole group (its sub-tracks follow it); any other track's
 *  light for that track alone. */
const ledLanes = (i: number) => (leads(S.project.tracks, i) ? groupLanes(S.project.tracks, i) : [i]);
export function toggleTrackLed(i: number) {
  const track = S.project.tracks[i];
  if (!track) return;
  const anySolo = anyTrackSolo();
  const audible = !track.muted && (!anySolo || track.solo);
  const patch = toggleLight(audible, anySolo);
  commit(ledLanes(i).map(j => trackOp(j, patch)).filter((o): o is Op => !!o), anySolo ? 'Solo' : 'Mute');
}

export function soloTrackLed(i: number) {
  const track = S.project.tracks[i];
  if (!track) return;
  const lanes = ledLanes(i);
  if (lanes.length === 1) {
    commit(exclusiveSoloOps(S.project.tracks, track, (item, solo, index) =>
      trackOp(index, { solo, muted: solo ? false : item.muted })), 'Solo');
    return;
  }
  // a group: solo it exclusively (every lane of it), or release it when it is the only thing soloed
  const inGroup = new Set(lanes), ts = S.project.tracks;
  const enable = !lanes.every(j => ts[j].solo) || ts.some((x, j) => !inGroup.has(j) && x.solo);
  commit(ts.flatMap((x, j) => {
    const solo = enable && inGroup.has(j);
    if (!!x.solo === solo) return [];
    const op = trackOp(j, { solo, muted: solo ? false : x.muted });
    return op ? [op] : [];
  }), 'Solo');
}

export function toggleInsertMute(id: Id) {
  const m = S.project.inserts.find(x => x.id === id); if (!m) return;
  // a strip of the selected group mutes or unmutes the whole group
  const group = selectedInserts(), ids = group.length > 1 && group.includes(id) ? group : [id];
  const patch = m.muted ? { muted: false } : { muted: true, solo: false };
  const ops = ids.map(x => insertOp(x, patch)).filter((o): o is Op => !!o);
  commit(ops, 'Mute');
}
/**
 * The light on a mixer strip (FL): lit = heard. A lit light goes out (a mute, with the strip's
 * group). A dark one comes back on (with its group too): a muted track unmutes, and one left out by another track's
 * solo joins the soloed ones, so the click is always heard.
 */
export function toggleInsertLed(id: Id) {
  const m = S.project.inserts.find(x => x.id === id); if (!m) return;
  if (heardInserts().has(id)) { toggleInsertMute(id); return; }
  // a strip of the selected group brings the whole group back, as its mute took the whole group out
  const group = selectedInserts(), ids = group.length > 1 && group.includes(id) ? group : [id];
  // any solo counts, the group's own included: a group holding the only soloed strip would
  // otherwise just unmute strips that are already unmuted, and the clicked one stays dark
  const soloElsewhere = id !== 0 && S.project.inserts.some(x => x.solo);
  const ops = ids.map(x => insertOp(x, soloElsewhere && x !== 0 ? { muted: false, solo: true } : { muted: false })).filter((o): o is Op => !!o);
  commit(ops, soloElsewhere ? 'Solo' : 'Mute');
}
/**
 * Solo from a strip's light (FL: right-click or Ctrl+click): this track alone. Again while it is
 * the only soloed one: no solo, every track back on.
 */
export function soloInsertLed(id: Id) {
  const m = S.project.inserts.find(x => x.id === id); if (!m || id === 0) return;
  commit(exclusiveSoloOps(S.project.inserts, m, (item, solo) =>
    insertOp(item.id, { solo, muted: solo ? false : item.muted })), 'Solo');
}
export function toggleInsertSolo(id: Id, add = false) {
  const m = S.project.inserts.find(x => x.id === id); if (!m || id === 0) return;
  if (m.solo) { setInsert(id, { solo: false }, 'Solo'); return; }
  const ops = S.project.inserts.map(x => x.id === id ? insertOp(x.id, { solo: true, muted: false }) : (!add && x.solo ? insertOp(x.id, { solo: false }) : null)).filter((o): o is Op => !!o);
  commit(ops, 'Solo');
}
export function removeTrack(id: number) {
  commit([{ op: 'removeTrack', id }], t('d.act.op.deltrack'));
}

/** Smart track naming & colour synchronisation (#559): one undoable batch. */
export function smartOrganizeTracks(indices?: readonly number[]) {
  const plan = planSmartTracks(rawOf(S.project), indices);
  if (!plan.ops.length) { say(t('a.pl.smartNone')); return; }
  commit(plan.ops, t('a.pl.smartUndo'));
  say(t('a.pl.smartDone', { tracks: plan.tracks, inserts: plan.inserts }));
}

/** Apply a colour gradient across selected mixer inserts (in mixer order) in one undo step. */
export function gradientInserts(ids: readonly Id[], colors: readonly string[]) {
  const ordered = S.project.inserts.filter(m => ids.includes(m.id));
  const ops = ordered.map((m, i) => insertOp(m.id, { color: colors[i] })).filter((o): o is Op => !!o);
  if (ops.length) commit(ops, t('a.ui.gradientUndo'));
}

/** Apply a colour gradient across the unique patterns/sources/automations of selected clips (in timeline order). */
export function gradientClips(ids: readonly Id[], colors: readonly string[]) {
  const clips = S.project.clips
    .filter(c => ids.includes(c.id))
    .sort((a, b) => a.track - b.track || a.start - b.start);
  const seen = new Set<string>();
  const targets: { kind: Clip['kind']; ref: Id }[] = [];
  for (const c of clips) {
    if (c.kind === 'comp') continue;
    const k = `${c.kind}:${c.ref}`;
    if (!seen.has(k)) { seen.add(k); targets.push({ kind: c.kind, ref: c.ref }); }
  }
  const ops: Op[] = [];
  targets.forEach((tg, i) => {
    const color = colors[i];
    if (!color) return;
    if (tg.kind === 'pat') {
      const p = S.project.patterns.find(x => x.id === tg.ref);
      if (p) ops.push({ op: 'putPattern', pattern: { ...copyPattern(rawOf(p)), color } });
    } else if (tg.kind === 'audio') {
      const s = S.project.sources.find(x => x.id === tg.ref);
      if (s) ops.push({ op: 'putSource', source: { ...plain(s), color } });
    } else if (tg.kind === 'auto') {
      const a = S.project.automations?.find(x => x.id === tg.ref);
      if (a) ops.push({ op: 'putAutomation', automation: { ...plain(a), color } });
    }
  });
  if (ops.length) commit(ops, t('a.ui.gradientUndo'));
}

/** A new lane at index `i`; `grouped`: it is a sub-track there (default: when it lands inside a group). */
export function insertTrack(i: number, grouped?: boolean) {
  const ids = S.project.tracks.map(t => t.id), movedId = allocId();
  commit(insertTrackOps(rawOf(S.project), i, movedId, grouped), t('d.act.op.addtrack'));
  shiftTakesOpen(ids, i, movedId);
}
export const addTrack = () => insertTrack(S.project.tracks.length);
/** Apply a lane rearrangement (lib/trackGroups `planTrackMove` / `planStep`) as one undo step. What is keyed by a
 *  slot's id (ids stay with their slots) follows the lanes: the open take lanes. */
function reorderTracks(plan: { order: number[]; grouped: boolean[] }, say_: string) {
  const ops = reorderTrackOps(rawOf(S.project), plan.order, plan.grouped);
  if (!ops.length) return false;
  const ids = S.project.tracks.map(tr => tr.id);
  const open = Object.fromEntries(plan.order.map((old, k) => [ids[k], U.takesOpen[ids[old]]]));
  commit(ops, t('d.act.op.movetrack'));
  setU('takesOpen', { ...U.takesOpen, ...open });
  say(say_);
  return true;
}
/** Move lane `i` up (`d` −1) or down (+1) with its clips: a group's first track moves its whole group past the
 *  neighbouring block, a sub-track moves inside its group, a lone track steps over a whole group. */
export function moveTrack(i: number, d: -1 | 1) {
  const plan = planStep(rawOf(S.project).tracks, i, d);
  if (!plan) return;
  const name = S.project.tracks[i]?.name ?? '';
  reorderTracks(plan, t(d < 0 ? 'd.act.trackUp' : 'd.act.trackDown', { name }));
}

/** Drag a lane header: lane `from` goes to index `to`, with its clips (one undo step). A group's first track
 *  takes its sub-tracks along; a lane dropped inside a group joins it (lib/trackGroups `planTrackMove`). */
export function moveTrackTo(from: number, to: number) {
  const gap = to > from ? to + 1 : to;
  const plan = planTrackMove(rawOf(S.project).tracks, from, gap);
  if (!plan) return;
  const name = S.project.tracks[from].name;
  reorderTracks(plan, t('d.act.trackMoved', { name, n: plan.order.indexOf(from) + 1 }));
}

/** FL's "Group with above track" (lane menu, or Right-click+G… here G over a lane header): track `i` becomes a
 *  sub-track of the group above, or leaves its group. One undo step. */
export function toggleGroupWithAbove(i: number) {
  const ts = rawOf(S.project).tracks, puts = toggleGroupAbove(ts, i);
  if (!puts.length) return;
  const joining = !!puts[0].grouped;
  commit(puts.map(track => ({ op: 'putTrack', track }) as Op), t(joining ? 'a.pl.groupTrackOp' : 'a.pl.ungroupTrackOp'));
  say(t(joining ? 'a.pl.trackGrouped' : 'a.pl.trackUngrouped', { name: ts[i].name, group: ts[groupHeads(ts)[i - 1 >= 0 ? i - 1 : 0]]?.name ?? '' }));
}
/** Fold or unfold the group led by track `i` (its sub-tracks become thin strips). View state like a lane's
 *  height: saved with the song, not an undo step. */
export function toggleFold(i: number, folded = !S.project.tracks[i]?.collapsed) {
  const puts = setFolded(rawOf(S.project).tracks, i, folded);
  if (!puts.length) return;
  commit(puts.map(track => ({ op: 'putTrack', track }) as Op), t(folded ? 'a.pl.foldOp' : 'a.pl.unfoldOp'));
  say(t(folded ? 'a.pl.folded' : 'a.pl.unfolded', { name: S.project.tracks[i].name }));
}
/** Fold or unfold every group (FL: Playlist › Tools › Collapse / Expand all grouped tracks). */
export function foldAll(folded: boolean) {
  const ts = rawOf(S.project).tracks;
  const puts = ts.flatMap((_, i) => setFolded(ts, i, folded));
  if (!puts.length) return;
  commit(puts.map(track => ({ op: 'putTrack', track }) as Op), t(folded ? 'a.pl.foldOp' : 'a.pl.unfoldOp'));
}

// ---------- mixer ----------
export function insertOp(id: Id, patch: Partial<Insert>): Op | null {
  const m = S.project.inserts.find(x => x.id === id); if (!m) return null;
  const { fx: _fx, ...rest } = plain(m); void _fx;
  return { op: 'putInsert', insert: { ...rest, fx: [], ...patch } as Insert };
}
export function setInsert(id: Id, patch: Partial<Insert>, label = t('d.act.mixer')) { const op = insertOp(id, patch); if (op) commit([op], label); }
export function selectInsert(id: Id) {
  if (U.deviceDock) setU({ deviceScope: 'insert', deviceEdit: 'effect' });
  const m = S.project.inserts.find(x => x.id === id);
  // a plain click on a strip outside the group drops the group; inside it, the group stays (to drag its faders)
  if (U.mixMulti.length && !U.mixMulti.includes(id)) setU('mixMulti', []);
  if (m && U.mixSel !== id) setU({ mixSel: id, fxSel: m.fx[0]?.id ?? null });
}
/**
 * The selected mixer strips: the current one first, then the rest of its group (Ctrl+Shift+click).
 * `mixMulti` holds every member of the group, and the group only counts while the current strip is
 * one of them: when something else moves the selection (a rack channel followed to its insert, an
 * effect opened), that strip is alone and never drags a stale group with it.
 */
export function selectedInserts(): Id[] {
  const ids = new Set(S.project.inserts.map(m => m.id));
  const g = U.mixMulti.filter(id => ids.has(id));
  return g.length > 1 && g.includes(U.mixSel) ? [U.mixSel, ...g.filter(id => id !== U.mixSel)] : [U.mixSel];
}
/** Ctrl+Shift+click on a strip (FL): add it to the selection, or take it out. */
export function toggleInsertSelected(id: Id) {
  const cur = selectedInserts();
  if (!cur.includes(id)) setU('mixMulti', [...cur, id]);
  else {
    const rest = cur.filter(x => x !== id);
    if (!rest.length) return; // the only selected strip stays selected
    const next = S.project.inserts.find(m => m.id === rest[0]);
    setU({ mixMulti: rest.length > 1 ? rest : [], ...(id === U.mixSel ? { mixSel: rest[0], fxSel: next?.fx[0]?.id ?? null } : {}) });
  }
  say(t('d.act.stripsSel', { n: selectedInserts().length }));
}
export function addInsert() {
  const id = allocId();
  commit([{ op: 'putInsert', insert: { id, name: 'Insert ' + S.project.inserts.length, color: FAMILY.fx, vol: VOL_UNITY, pan: 0, muted: false, solo: false, fx: [] } }], t('d.act.op.addinsert'));
  setU({ mixSel: id, fxSel: null });
}
/**
 * Alt+← / → (FL): move an insert one place left / right in the mixer. Its effects, sends, and the
 * channels, tracks and clips routed to it go with it (they refer to it by id); only its number
 * changes. The master stays first. False when it cannot move (said why).
 */
export function moveInsert(id: Id, d: number): boolean {
  const list = S.project.inserts, from = list.findIndex(m => m.id === id);
  if (from < 0) return false;
  // the key was taken from the time markers: say why nothing moved
  if (from === 0) { say(t('c.mix.moveFirst', { name: 'Master' })); return false; }
  const to = from + d;
  if (to < 1 || to >= list.length) { say(t(d < 0 ? 'c.mix.moveFirst' : 'c.mix.moveLast', { name: insertWord(from) })); return false; }
  return moveInsertTo(id, to);
}
/** An insert as the status bar names it: its own name, or "Insert 3" for a default one. */
function insertWord(i: number) {
  const m = S.project.inserts[i];
  return isDefaultInsertName(m.name) || !m.name.trim() ? t('b.pe.insWord', { n: i }) : tName(m.name);
}
/**
 * Drag a strip by its name (or Alt+← / →): insert `id` goes to position `to` (1‥n−1; the master
 * stays first), as one undo step. Everything that refers to it by id goes with it.
 */
export function moveInsertTo(id: Id, to: number): boolean {
  const list = S.project.inserts, from = list.findIndex(m => m.id === id);
  if (from < 1 || to < 1 || to >= list.length || to === from) return false;
  const name = insertWord(from);
  commit([{ op: 'moveInsert', id, to }], t('c.mix.undoMove'));
  say(t('c.mix.moved', { name, n: to, of: list.length - 1 }));
  return true;
}
export function removeInsert(id: Id) {
  const m = S.project.inserts.find(x => x.id === id);
  if (m) allFx(m).forEach(f => closePlug(f.id));
  commit([{ op: 'removeInsert', id }], t('d.act.op.delinsert'));
  if (U.mixSel === id) setU({ mixSel: 0, fxSel: null });
}

// ---------- effects ----------
export function fxOp(fx: Fx, insId?: Id): Op {
  const ins = insId ?? findFx(fx.id)?.m.id ?? 0;
  return { op: 'putFx', insertId: ins, fx: plain(fx) };
}
/** A chain of an effect rack that an effect goes into, instead of onto the insert itself. */
export interface IntoChain { rack: Id; chain: Id }
/** The op that puts new effects at the end of an insert, or of a rack's chain on it. */
function appendFx(insId: Id, list: Fx[], into?: IntoChain): Op[] {
  if (!into) return list.map(fx => ({ op: 'putFx', insertId: insId, fx }));
  return fxChainsOp(into.rack, chains => chains.map(c => (c.id === into.chain ? { ...c, fx: [...c.fx, ...list] } : c)));
}
export function addFx(insId: Id, type: AnyBuiltinKind, preset?: number, into?: IntoChain) {
  if (!S.catalog) return;
  let f = newFx(S.catalog, allocId(), type, S.project.bpm);
  if (preset != null && preset > 0 && presetList(S.catalog, type)[preset]) f = loadPresetFx(S.catalog, f, preset, S.project.bpm);
  if (type === 'stinRack') { if (into) { say(t('b.rack.noNest')); return; } f.rack = { chains: [newFxChain()] }; }
  commit(appendFx(insId, [f], into), t('d.act.op.addfx'));
  setU({ mixSel: insId, fxSel: f.id });
  openPlug(f.id);
  const pr = presetList(S.catalog, type)[preset ?? 0];
  say(t('d.act.added', { name: fxDisplayName(type, tName(S.catalog.types[type]?.name ?? type)) }) + (pr ? t('d.act.added.preset', { name: tName(pr.name) }) : ''));
  // a Master starts by listening to the song it sits on (its controls are neutral until then)
  if (type === 'master' && S.project.clips.length) void masterListen(f.id);
}
/** Put a scanned plugin on an insert. One that cannot run here (`unsupported`) is refused with its reason. */
export function addPlugin(insId: Id, info: PluginInfo, into?: IntoChain): boolean {
  if (info.unsupported) { say(t('d.act.pluginUnsupported', { name: info.name, why: info.unsupported })); return false; }
  const f: Fx = { id: allocId(), type: 'plugin', bypass: false, preset: null, params: {}, plugin: { format: info.format, path: info.path, cid: info.cid, name: info.name, vendor: info.vendor } };
  commit(appendFx(insId, [f], into), t('d.act.op.addplugin', { format: PLUGIN_FORMAT_LABEL[info.format] }));
  setU({ mixSel: insId, fxSel: f.id });
  openPlug(f.id);
  say(t('d.act.added', { name: info.name }));
  return true;
}
/**
 * Effects dragged onto another mixer insert (FL): moved to the end of its chain — the running
 * instance, its automation and an open window go with it — or, with `copy`, copied there (a hosted
 * plugin with its current sound). One undo step.
 */
export async function moveFxTo(fxIds: Id[], toIns: Id, copy: boolean, into?: IntoChain) {
  const target = S.project.inserts.find(m => m.id === toIns); if (!target) return;
  const from = (id: Id) => rackHolding(S.project.inserts, id);
  const stays = (id: Id, m: Insert) => (into ? from(id)?.chain.id === into.chain : m.id === toIns && !from(id));
  const list = fxIds.map(id => findFx(id)).filter((x): x is NonNullable<typeof x> => !!x && (copy || !stays(x.f.id, x.m)));
  if (!list.length) return;
  if (into && list.some(x => x.f.type === 'stinRack')) { say(t('b.rack.noNest')); return; }
  const ops: Op[] = [];
  // a sidechain goes along while the target can listen to it (not to itself, no loop)
  const keyed = (fx: Fx): Fx => { for (const f of allFx({ fx: [fx] })) if (f.key != null && keyError(S.project, toIns, f)) delete f.key; return fx; };
  const moved: Fx[] = [];
  for (const { f } of list) {
    if (!copy) { ops.push({ op: 'removeFx', fxId: f.id }); moved.push(keyed(plain(f))); continue; }
    // the plugins' sounds first: they are asked for by the ids the copies do not have
    const src = plain(f);
    for (const x of allFx({ fx: [src] })) if (x.type === 'plugin' && x.plugin && !S.fxErrors[x.id]) {
      try { x.plugin = { ...x.plugin, state: await be().pluginState(x.id) }; } catch (e) { console.warn(e); }
    }
    moved.push(keyed(renumberFx(src, allocId)));
  }
  if (into) {
    // the rack as it is once the moved effects have left it
    const gone = new Set(copy ? [] : list.map(x => x.f.id));
    ops.push(...fxChainsOp(into.rack, chains => chains.map(c => {
      const kept = c.fx.filter(x => !gone.has(x.id));
      return { ...c, fx: c.id === into.chain ? [...kept, ...moved] : kept };
    })));
  } else ops.push(...moved.map((fx): Op => ({ op: 'putFx', insertId: toIns, fx })));
  const one = list.length === 1 ? fxName(list[0].f) : t('d.act.fxN', { n: list.length });
  commit(ops, t(copy ? 'd.act.op.copyfx' : 'd.act.op.movefx'));
  setU({ mixSel: toIns, fxSel: moved[moved.length - 1].id });
  say(t(copy ? 'd.act.fxCopied' : 'd.act.fxMoved', { name: one, to: into ? t('b.rack.theRack') : insName(target) }));
  return true;
}
export function removeFx(fxId: Id) {
  for (const f of allFx({ fx: [findFx(fxId)?.f].filter(f => !!f) as Fx[] })) closePlug(f.id);
  closePlug(fxId);
  commit([{ op: 'removeFx', fxId }], t('d.act.op.delfx'));
  if (U.fxSel === fxId) setU('fxSel', null);
}
export function toggleBypass(fxId: Id) {
  const ff = findFx(fxId); if (!ff) return;
  commit([fxOp({ ...plain(ff.f), bypass: !ff.f.bypass }, ff.m.id)], 'Bypass');
  say(fxName(ff.f) + (ff.f.bypass ? ' · bypass' : t('d.act.active')));
}
/** FL-style: bypass every effect of an insert, or turn them all back on if all are bypassed. */
/** Effects that were on when "N FX" switched an insert off, so switching back restores them. */
const fxWasOn = new Map<Id, Set<Id>>();
/** Switch an effect to another built-in type in place (e.g. clean compressor ↔ FET); default preset. */
/** "Restore original sound": a suite device an older effect opened in becomes that effect again (op `restoreFx`; undo brings the upgrade back). */
export function restoreFx(fxId: Id) {
  const ff = findFx(fxId); if (!ff?.f.original) return;
  commit([{ op: 'restoreFx', fxId }], t('d.act.op.restorefx'));
  say(t('c.suite.restored', { name: fxName(ff.f.original) }));
}

export function swapFxType(fxId: Id, type: AnyBuiltinKind) {
  const ff = findFx(fxId); if (!ff || !S.catalog || ff.f.type === type) return;
  const idx = ff.m.fx.findIndex(f => f.id === fxId), held = rackHolding(S.project.inserts, fxId);
  const f = newFx(S.catalog, allocId(), type, S.project.bpm);
  f.bypass = ff.f.bypass;
  commit(held ? fxChainsOp(held.rack.id, chains => chains.map(c => ({ ...c, fx: c.fx.map(x => (x.id === fxId ? f : x)) })))
    : [{ op: 'removeFx', fxId }, { op: 'putFx', insertId: ff.m.id, fx: f, index: idx }], t('d.act.op.comptype'));
  closePlug(fxId); openPlug(f.id);
  say(t('d.act.defaults', { name: fxDisplayName(type, tName(S.catalog.types[type]?.name ?? type)) }));
}
export function toggleInsertFx(insId: Id) {
  const m = S.project.inserts.find(x => x.id === insId); if (!m || !m.fx.length) return;
  const on = m.fx.some(f => !f.bypass);
  if (on) fxWasOn.set(m.id, new Set(m.fx.filter(f => !f.bypass).map(f => f.id)));
  const keep = fxWasOn.get(m.id);
  const restore = !on && keep && m.fx.some(f => keep.has(f.id));
  commit(m.fx.map(f => fxOp({ ...plain(f), bypass: on ? true : restore ? !keep!.has(f.id) : false }, m.id)), on ? t('d.act.op.fxoff') : t('d.act.op.fxon'));
  if (!on) fxWasOn.delete(m.id);
  say(insName(m) + t(on ? 'd.act.fxoff' : 'd.act.fxon'));
}
export const fxName = (f: Fx) => f.type === 'plugin' ? (f.plugin?.name ?? 'Plugin') : fxDisplayName(f.type, S.catalog?.types[f.type]?.name ?? f.type);
export function loadPreset(fxId: Id, i: number) {
  const ff = findFx(fxId); if (!ff || !S.catalog) return;
  const list = presetList(S.catalog, ff.f.type); if (!list.length) return;
  const nf = loadPresetFx(S.catalog, plain(ff.f), i, S.project.bpm);
  commit([fxOp(nf, ff.m.id)], 'Preset');
  say(fxName(ff.f) + ' · ' + t('d.act.preset', { i: (nf.preset ?? 0) + 1, n: list.length, name: tName(list[nf.preset ?? 0].name) }));
}
export function stepPreset(fxId: Id, d: number) {
  const ff = findFx(fxId); if (!ff) return;
  const info = presetInfo(S.catalog, ff.f, S.project.bpm);
  loadPreset(fxId, info.idx < 0 ? (d > 0 ? 0 : -1) : info.idx + d);
}

// ---------- windows ----------
/** Default window width per effect type (the window opens at it, narrower on a small screen). `null` = the generic 580 px on purpose. Exhaustive over `Fx['type']`, so a new effect has to decide this. */
export const PLUG_W: Record<Fx['type'], number | null> = { eq: 780, comp: null, sat: null, delay: 760, reverb: 700, limit: null, enhance: 560, fet: 700, deess: 680, tune: 800, denoise: 640, voice: 700, vocoder: 840, rider: null, half: 760, warp: 820, pump: 600, chorus: 700, phaser: 700, gate: 720, filter: 760, stereo: 660, multiband: 720, patina: 900, bloom: 1120, build: 920, forge: 940, expanse: 940, lens: 940, contour: 940, grip: 940, carve: 940, crest: 940, gyre: 940, lyric: 940, grove: 940, stinRack: 780, master: 860, analyzer: 900, chords: 900, keystone: 900, plugin: 640 };
/** Open (or bring to front) an effect window. The newest/most recently focused window is always on top. */
/** Playlist to the front: floating windows go behind it (they keep their place and state); docked panels stay. */
/** F5 / a click on the Playlist: every floating window steps aside (effects, pattern windows, the sample, channel and pitch editors). */
export function playlistFront() { tuckBelow(U.zTop); }
/** The floating windows up to stack place `z` step behind the workspace; one opened or raised later shows on its own. */
export function tuckBelow(z: number) {
  if (!shownFloating().some(f => f.z <= z)) return;
  setU({ plugsHidden: true, tuckZ: U.plugsHidden ? Math.max(U.tuckZ, z) : z });
}
/**
 * A plain click in the workspace (a docked Channel Rack / Piano roll, the Playlist) sends the
 * floating windows behind it. Not one in the Browser: it is where you pick sounds for the window
 * you are working in (FL: clicking a sample to hear it keeps the Channel rack up). It acts on release and only without a drag, so dragging
 * a sample from the Browser onto a floating Channel Rack keeps the rack; a window the click itself opens
 * (an effect slot) comes after `z` and stays in front.
 */
export function tuckOnClick(e: PointerEvent) {
  if (e.button !== 0) return;
  // the docked Mixer's effect windows belong to it: muting, selecting or adjusting a strip keeps the EQ you are listening to
  // and so do Play, Record and the recording strip: they play what the open window shows
  if ((e.target as Element | null)?.closest?.('.mixdock, .browser, .tband, .recstrip')) return;
  const sx = e.clientX, sy = e.clientY, z = U.zTop;
  const done = (ev: PointerEvent) => {
    window.removeEventListener('pointerup', done, true); window.removeEventListener('pointercancel', done, true);
    if (ev.type === 'pointerup' && Math.hypot(ev.clientX - sx, ev.clientY - sy) < 5) tuckBelow(z);
  };
  window.addEventListener('pointerup', done, true); window.addEventListener('pointercancel', done, true);
}
export function showPlugs() { setU('plugsHidden', false); }

/** The real-time Pitch Correct effect onto insert `insId` (key and scale from the caller, e.g. the pitch editor's). */
export function addPitchCorrect(insId: Id, ks?: { key: number; scale: number }) {
  if (!S.catalog || insId === 0) return;
  const f = newFx(S.catalog, allocId(), 'lyric', S.project.bpm);
  f.params = { ...f.params, mode: 0 };
  if (ks) f.params = detectedPitchKeyParams(f, ks.key, ks.scale);
  commit([{ op: 'putFx', insertId: insId, fx: f }], t('d.act.op.addfx'));
  setU({ mixSel: insId, fxSel: f.id });
  openPlug(f.id);
  const m = S.project.inserts.find(x => x.id === insId);
  say(t('d.pc.added', { name: m ? insName(m) : '' }));
}
/**
 * Open an effect. A hosted plugin shows its own window (FL: StinStudio's header with a gear above the plugin's
 * interface); StinStudio's window for it comes up when it has none, or from that gear (`settings`).
 */
export function openPlug(fxId: Id, settings = false) {
  const dockFx = findFx(fxId);
  if (!settings && U.deviceDock && !U.mixView && dockFx && dockFx.m.fx.some(f => f.id === fxId) && dockFx.f.type !== 'plugin') {
    setU({ deviceScope: 'insert', deviceEdit: 'effect', mixSel: dockFx.m.id, fxSel: fxId });
    closePlug(fxId); return;
  }
  if (!settings && findFx(fxId)?.f.type === 'plugin') { void showPlugin(fxId, () => openPlugWindow(fxId)); return; }
  openPlugWindow(fxId);
}
/**
 * The gear in an effect plugin's own window (FL's wrapper settings): StinStudio's window with the
 * parameter list takes that window's place. The plugin's window stays above the app, so left
 * open it would hide StinStudio's window; "Show plugin window" there brings it back.
 */
export function plugSettings(fxId: Id) {
  if (U.deviceDock && !U.mixView) closeDeviceDock();
  openPlugWindow(fxId);
  if (pluginWindowOpen(fxId)) void closePluginWindow(fxId);
}
/** StinStudio's own window for an effect (for a plugin: its parameters, under the gear). */
function openPlugWindow(fxId: Id) {
  const ex = U.plugs.find(p => p.fxId === fxId);
  if (ex) { plugFront(fxId, true); return; }
  const ty = findFx(fxId)?.f.type;
  const w = Math.min((ty && PLUG_W[ty]) ?? 580, window.innerWidth - 40), n = U.plugs.length;
  const z = U.zTop + 1;
  setU({ zTop: z, plugs: [...U.plugs, { fxId, x: clamp(140 + (n % 8) * 28, 10, window.innerWidth - w - 10), y: clamp(64 + (n % 8) * 28, 10, window.innerHeight - 200), w, z }] });
}
export const closePlug = (fxId: Id) => setU('plugs', U.plugs.filter(p => p.fxId !== fxId));
/** Raise a window above all others (array order stays put, so canvases are never re-created). */
export function plugFront(fxId: Id, force = false) {
  const p = U.plugs.find(x => x.fxId === fxId); if (!p) return;
  if (!force && p.z === U.zTop && !tucked(p.z)) return;
  const z = U.zTop + 1;
  setU('zTop', z);
  setU('plugs', x => x.fxId === fxId, 'z', z);
}
export const topPlug = () => U.plugs.reduce<typeof U.plugs[number] | null>((a, p) => (!a || p.z > a.z ? p : a), null);
export function movePlug(fxId: Id, x: number, y: number) { setU('plugs', p => p.fxId === fxId, { x, y }); }
/** The sample editor of an audio or comp clip (`take`: the comp's take to show). */
export function openEditor(id: Id, take?: Id) {
  const c = S.project.clips.find(x => x.id === id); if (!c || (c.kind !== 'audio' && c.kind !== 'comp')) return;
  openSampleEditor({ kind: 'clip', id, ...(take != null ? { take } : {}) });
  setU('sel', [id]);
}
export function openSampleEditor(target: SampleTarget, position?: { x: number; y: number }) {
  if (U.previewing) void be().previewStop();
  const w = Math.min(U.editor?.w ?? 620, window.innerWidth - 20);
  const x = U.editor?.x ?? position?.x ?? (window.innerWidth - w) / 2;
  const y = U.editor?.y ?? position?.y ?? 64;
  const z = U.zTop + 1;
  setU({ zTop: z, editor: { ...target, x: clamp(x, 0, window.innerWidth - w), y, w, z } });
}
/** The sample editor over the plugin / pattern windows (it is used last). */
export function editorFront() {
  if (!U.editor || ((U.editor.z ?? 0) === U.zTop && !tucked(U.editor.z))) return;
  const z = U.zTop + 1;
  setU('zTop', z); setU('editor', ed => ed && { ...ed, z });
}
/** Writes a new file with only the part the clip plays; the clip plays it (one undo step). */
export async function trimClip(id: Id) {
  try { await enqueue(() => be().trimClip(id)); say(t('d.smp.trimmed')); }
  catch (e) { say(t('d.smp.trimfail', { err: String(e) })); void resync(); }
}
export function closeEditor() { stopSamplePreview(); setU('editor', null); }
/** Stops a ringing sample preview (the editor window stays open). */
export function stopSamplePreview() { if (U.previewing) void be().previewStop(); }
/** The note-based pitch editor of an audio clip. */
export function openPitchEditor(id: Id, melody?: { channel: Id; span?: [number, number] | null }) {
  const c = S.project.clips.find(x => x.id === id); if (!c || c.kind !== 'audio') return;
  // already open on this clip: keep its place, only pass the melody on
  const z = U.zTop + 1;
  if (U.pitchEd?.clipId === id) { setU({ zTop: z }); setU('pitchEd', ed => ed && { ...ed, z, ...(melody ? { melody } : {}) }); return; }
  const w = Math.min(1180, window.innerWidth - 40), h = Math.min(600, window.innerHeight - 90);
  setU({ zTop: z, pitchEd: { clipId: id, x: Math.max(20, (window.innerWidth - w) / 2), y: Math.max(44, (window.innerHeight - h) / 2 - 20), w, h, z, melody }, sel: [id] });
}
/** The pitch editor over the plugin / pattern windows (it is used last). */
export function pitchFront() {
  if (!U.pitchEd || ((U.pitchEd.z ?? 0) === U.zTop && !tucked(U.pitchEd.z))) return;
  const z = U.zTop + 1;
  setU('zTop', z); setU('pitchEd', ed => ed && { ...ed, z });
}
export const closePitchEditor = () => { stopSamplePreview(); setU('pitchEd', null); };

export function openMusicAnalysis(args: { clipId?: Id; fxId?: Id }) {
  setU('musicWin', args);
}
export const closeMusicAnalysis = () => setU('musicWin', null);

/** Set project BPM and scale `clipId`'s length/offset so it still covers the same seconds of audio. */
export function applyDetectedTempo(bpm: number, clipId?: Id) {
  const nb = clamp(Math.round(bpm * 100) / 100, 20, 999);
  const oldBpm = S.project.bpm;
  const ops: Op[] = [{ op: 'setBpm', bpm: nb }];
  if (clipId != null && Math.abs(nb - oldBpm) > 1e-6) {
    const c = S.project.clips.find(x => x.id === clipId);
    if (c && c.kind === 'audio') {
      const ratio = nb / oldBpm;
      const nc: Clip = {
        ...plain(c),
        offset: c.offset * ratio,
        len: clamp(c.len * ratio, 1 / 16, TOTAL - c.start),
      };
      ops.push({ op: 'putClips', clips: [nc] });
    }
  }
  commit(ops, t('d.act.op.detected'));
  say(t('d.act.tempoSet', { bpm: nb.toFixed(2) }));
}

/** Apply detected key/scale (1 = Major, 2 = Minor) to one Pitch Correct instance or all of them in the project. */
/** Makes `root` (major or minor) the song key: the one the Piano roll, the Pitch Editor and the key badge use. */
export function setProjectKey(root: number, minor: boolean) {
  commit([setKeyOp(root, minor ? 2 : 1)], t('b.pr.keySet'));
  recheckProjectKey();
}

export function applyKeyToTune(root: number, minor: boolean, targetFxId?: Id | 'all') {
  const scale = minor ? 2 : 1;
  const ops: Op[] = [];
  for (const ins of S.project.inserts) {
    for (const f of allFx(ins)) {
      if (!isPitchCorrect(f)) continue;
      if (targetFxId != null && targetFxId !== 'all' && f.id !== targetFxId) continue;
      ops.push(fxOp({ ...plain(f), params: detectedPitchKeyParams(plain(f), root, scale) }, ins.id));
    }
  }
  if (!ops.length) return;
  commit(ops, t('d.act.op.pckey'));
  const names = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
  say(t('d.act.pckey', { key: names[root % 12], mode: t(minor ? 'd.act.minor' : 'd.act.major') }) + (ops.length > 1 ? t('d.act.inst', { n: ops.length }) : ''));
}

// ---------- view ----------
/** Playlist zoom limits, px per beat (at the most, a 16th is 256 px: detailed drum editing, as in FL Studio). */
export const BW_MIN = 4, BW_MAX = 1024;
export function zoomAt(f: number) { setU('bw', clamp(U.bw * f, BW_MIN, BW_MAX)); }
export function setSnap(v: number) {
  setU('snap', v);
  say(v < 0 ? t('d.act.snapauto', { name: snapName(snapRes(-1, U.bw)) }) : t('d.act.snap', { name: snapName(v) }));
}

// ---------- master listen ----------
const [listening, setListening] = createSignal<Record<number, number>>({});
/** Progress 0..1 of a running listen on Master `fxId`, or undefined. */
export const masterListening = (fxId: Id): number | undefined => listening()[fxId];
/** The Master listens to the whole song as it reaches it and sets every control (the shared
 *  action `stinstudio master-listen`): one undo step. Runs in the edit queue like Auto Vocal, so it
 *  follows the edits before it and the ones after it wait for its result. */
export async function masterListen(fxId: Id, target?: number): Promise<MasterListenResult | null> {
  if (listening()[fxId] != null) return null;
  setListening(m => ({ ...m, [fxId]: 0 }));
  try {
    const r = await enqueue(() => be().masterListen({ fxId, target, label: t('c.ms.op') }, p => setListening(m => (m[fxId] == null ? m : { ...m, [fxId]: p }))));
    await resync();
    const L = r.listen;
    say(L.short ? t('c.ms.short', { outL: L.outLufs.toFixed(1) })
      : L.guarded ? t('c.ms.doneGuard', { outL: L.outLufs.toFixed(1), target: MASTER_TARGETS[L.target] ?? -12 })
      : t('c.ms.done', { outL: L.outLufs.toFixed(1), tp: L.outTp.toFixed(1) }));
    return r;
  } catch (e) {
    const m = String((e as Error)?.message ?? e);
    say(/cancel/i.test(m) ? t('c.ms.cancelled') : t('c.ms.failed', { e: m }));
    void resync();
    return null;
  } finally {
    setListening(m => { const n = { ...m }; delete n[fxId]; return n; });
  }
}
export function masterListenCancel() { void be().masterListenCancel(); }

const [crestExplain, setCrestExplain] = createSignal<Record<number, string[]>>({});
/** What Crest's Master assistant explained last time, per effect (this session). */
export const crestAssistNotes = (fxId: Id): string[] | undefined => crestExplain()[fxId];
/** Crest's own Master assistant, with the Master listen's progress and Stop. */
export async function crestAssist(fxId: Id) {
  if (listening()[fxId] != null) return;
  setListening(m => ({ ...m, [fxId]: 0 }));
  try {
    const r = await enqueue(() => be().crestAssist(fxId, p => setListening(m => (m[fxId] == null ? m : { ...m, [fxId]: p }))));
    await resync();
    setCrestExplain(m => ({ ...m, [fxId]: r.explain }));
    say(t('c.crest.done', { lufs: r.lufs.toFixed(1), tp: r.truePeakDb.toFixed(1) }));
  } catch (e) {
    const m = String((e as Error)?.message ?? e);
    say(/cancel/i.test(m) ? t('c.ms.cancelled') : t('c.ms.failed', { e: m }));
    void resync();
  } finally {
    setListening(m => { const n = { ...m }; delete n[fxId]; return n; });
  }
}

// ---------- auto vocal ----------
let autoVocalBusy = false;
/** Analyse an audio clip and put the calibrated vocal chain on its track's insert — the whole
 *  journey on the shared action (`stinstudio auto-vocal`): the recorded take stays intact,
 *  adaptive repair is before the calibrated live rider and dynamics, and the chain is one
 *  undoable edit. The older explicit CLI bake journey remains available. */
export async function autoVocal(clipId: Id, style: 'natural' | 'hard' = 'natural') {
  const c = S.project.clips.find(x => x.id === clipId);
  if (!c || c.kind !== 'audio' || autoVocalBusy) return;
  const tr = S.project.tracks[c.track]; if (!tr) return;
  const ins = S.project.inserts.find(m => m.id === tr.insert);
  if (!ins || ins.id === 0) { say(t('d.act.av.assign')); return; }
  autoVocalBusy = true;
  say(t('d.act.av.analyze'));
  try {
    const r = await enqueue(() => be().autoVocal({ clipId, style, noBake: true, label: t('d.act.op.av') }, stage => {
      if (stage === 'bake') say(t('d.act.av.level'));
    }));
    await resync();
    setU({ mixSel: r.insertId });
    say(t(r.riderBaked ? 'd.act.av.done.rb' : 'd.act.av.done', { n: r.fxCount, name: insName(ins) })
      + t('d.act.av.spread', { a: r.spread[0].toFixed(1), b: r.spread[1].toFixed(1) })
      + (r.key ? t('d.act.av.key', { key: r.key }) : t('d.act.av.nokey'))
      + (r.warnings.length ? ' · ' + r.warnings[0] : ''));
  } catch (e) { say(t('d.act.av.fail', { err: String(e) })); void resync(); }
  autoVocalBusy = false;
}

/** Auto vocal on a comp: flatten it to one audio clip first (Ctrl+Z undoes both steps). */
export async function autoVocalComp(clipId: Id, style: 'natural' | 'hard' = 'natural') {
  const c = S.project.clips.find(x => x.id === clipId); if (!c || c.kind !== 'comp') return;
  const { track, start } = c;
  say(t('d.act.av.flatten'));
  try { await enqueue(() => be().flattenComp(clipId)); } catch (e) { say(t('d.act.av.flatfail', { err: String(e) })); return; }
  const a = S.project.clips.filter(x => x.kind === 'audio' && x.track === track && Math.abs(x.start - start) < 1e-6)[0]
    ?? S.project.clips.filter(x => x.kind === 'audio' && x.track === track).sort((p, q) => Math.abs(p.start - start) - Math.abs(q.start - start))[0];
  if (!a) { say(t('d.act.av.noflat')); return; }
  await autoVocal(a.id, style);
}
