// Chop's instruments from other samplers and its portable save (the engine side is
// crates/engine/src/engine/chop_import.rs): an SFZ, SoundFont or Decent Sampler file, or a folder of
// recordings mapped by their names, loaded into a Chop Multi — on a new sampler channel, in place of a
// channel picked in Replace, or as the zones of a Chop already in Multi mode — always one undo step with
// the recordings it brings; a single sample put in Chop; and a Chop Multi saved as an .sfz with its
// recordings.
import { be } from '../api/backend';
import type { Channel, ChopState, Id, Op, Project, SoundFontPreset } from '../api/types';
import { chopCatalog, chopOf, kitOf, MODE_MULTI, partsOf, withChopKitPreset, withChopOn, withParts } from '../lib/chop';
import { nextRoleColor } from '../lib/color';
import { baseName } from '../lib/format';
import { t, tName } from '../lib/i18n';
import { createSignal } from '../lib/reactive';
import { guessIcon } from '../ui/instIcons';
import { commit, enqueue, resync } from './edit';
import { addChannelOps, chanById, channels, chanOp, samplerChannel, selectChannel, sourceInUse } from './pattern';
import { allocId, S } from './store';
import { openMenu, say, type MenuItem } from './ui';

/** The part each Chop channel's zone editor shows (kept while the window is closed and opened again): a load into the
 *  channel replaces that part's map, and "Save as SFZ…" saves it. */
export const [shownPart, setShownPart] = createSignal<Record<number, number>>({});
/** The part channel `c`'s editor shows (in range). */
export const chopPartShown = (c: Channel) => Math.max(0, Math.min(partsOf(chopOf(c)).length - 1, shownPart()[c.id] ?? 0));

/** The project sources a Chop state's zone maps play (every part's). */
const mapSources = (v: ChopState | null | undefined): Id[] =>
  v?.multi ? [...new Set(partsOf(v).flatMap(p => [...p.sfz.matchAll(/sample=src(\d+)/g)].map(m => +m[1])))] : [];

/** Whether anything in `p` still plays source `id`: a clip, a take, a sampler channel, a Hybrid, a Chop zone map or a Pulse lane. */
export function playsSource(p: Pick<Project, 'clips' | 'channels' | 'comps'>, id: Id): boolean {
  return sourceInUse(p, id) || (p.channels ?? []).some(c =>
    (c.kind === 'hybrid' && c.hybrid?.sample === id) || (c.kind === 'sample' && mapSources(c.chop).includes(id))
    || (c.kind === 'synth' && Object.values(c.synth.pulse?.samples ?? {}).includes(id)));
}

/** `removeSource` for the recordings channel `was`'s zone maps played that nothing plays once `next` takes its place
 *  (a map replaced by a load leaves none behind unused); in the same undo step as the load. */
function droppedMapSources(was: Channel, next: Channel): Op[] {
  const old = was.kind === 'sample' ? mapSources(was.chop) : [];
  if (!old.length) return [];
  const after = { ...S.project, channels: (S.project.channels ?? []).map(c => (c.id === was.id ? next : c)) };
  return old.filter(id => S.project.sources.some(s => s.id === id) && !playsSource(after, id)).map(id => ({ op: 'removeSource', id }) as Op);
}

/** Sampler instrument files Chop loads (by extension). */
export const isInstrumentFile = (path: string) => /\.(sfz|sf2|sf3|dspreset)$/i.test(path);
const isSoundFont = (path: string) => /\.sf[23]$/i.test(path);

/** Whether loading an instrument on `c` replaces its zones: Chop on it, in Multi mode. */
export function loadsInto(c: Channel | null | undefined): boolean {
  const v = c ? chopOf(c) : null;
  return !!v && Math.round(v.params.mode ?? 0) === MODE_MULTI;
}

/** Where a load lands: into `into`'s Chop Multi (when it is in Multi mode), in place of `replace` (keeping its place,
 *  notes, mixer and colour), or as a new channel at `index` (default: the end). */
export interface ChopTarget { into?: Channel; replace?: Channel; index?: () => number | undefined }

/** What a Replace keeps of the channel it replaces. */
const kept = (c: Channel) => ({ id: c.id, color: c.color, vol: c.vol, pan: c.pan, mute: c.mute, solo: c.solo, insert: c.insert, ...(c.group ? { group: c.group } : {}) });

/** Puts a made sampler channel where `target` says: one commit (the import's recordings join it). Its id, or null. */
async function place(made: Channel, target: ChopTarget, label: string): Promise<Id | null> {
  const rep = target.replace && chanById(target.replace.id);
  if (rep) {
    const next = { ...made, ...kept(rep) } as Channel;
    if (!await commit([{ op: 'putChannel', channel: next }, ...droppedMapSources(rep, next)], label)) return null;
    return rep.id;
  }
  const c = { ...made, color: nextRoleColor(guessIcon(made.name) ?? 'sample', channels().map(x => x.color)) };
  if (!await commit(addChannelOps([c], () => target.index?.()), label)) return null;
  return c.id;
}

/** Loads instrument file (or folder) `path` (`preset`: a SoundFont's) into a Chop Multi at `target`. Resolves to the
 *  channel's id, null when nothing was loaded (the reason is said). */
export async function chopImportPath(path: string, target: ChopTarget = {}, preset?: number): Promise<Id | null> {
  say(t('c.ci.busy', { name: baseName(path) }));
  try {
    const r = await enqueue(() => be().chopImport(path, preset));
    // the recordings arrived with the engine's state; the edit below is the undo step that takes them
    await resync();
    if (!S.project.sources.some(s => s.id === r.sourceId)) throw new Error('the recordings are missing');
    const into = target.into && chanById(target.into.id);
    let id: Id | null;
    if (into && loadsInto(into)) {
      // the channel's other Chop settings stay, and its other parts, Stream and Purge: only the zones of the part its
      // editor shows change
      const v = chopOf(into)!, part = chopPartShown(into), sfz = r.chop.multi?.sfz ?? '';
      const had = !!v.multi;
      let chop: ChopState = withParts(v, partsOf(v).map((p, i) => (i === part ? { ...p, sfz } : p)));
      if (chop.multi && (part === 0 || !had)) chop = { ...chop, multi: { ...chop.multi, from: r.chop.multi?.from } };
      // the loaded map plays at its recordings' level; an older Multi's other parts keep theirs (12 dB under): the whole
      // Multi turns to its recordings' level when no other part has zones, else the loaded part alone does
      if (chop.multi && r.chop.multi?.unity && !chop.multi.unity) {
        const ps = partsOf(chop);
        chop = ps.every((p, i) => i === part || !p.sfz.trim())
          ? { ...chop, multi: { ...chop.multi, unity: true } }
          : withParts(chop, ps.map((p, i) => (i === part ? { ...p, set: { ...p.set, unity: true } } : p)));
      }
      const next = { ...into, chop } as Channel;
      id = await commit([chanOp(next), ...droppedMapSources(into, next)], t('c.ci.undo')) ? into.id : null;
    } else {
      const made = { ...samplerChannel(allocId(), { id: r.sourceId, name: r.name, color: r.color }, r.root), chop: r.chop } as Channel;
      id = await place(made, target, t('c.ci.undo'));
    }
    if (id == null) return null;
    selectChannel(id);
    const args = { name: r.name, zones: r.zones, samples: r.samples };
    say(r.warnings.length ? t('c.ci.doneWarn', { ...args, n: r.warnings.length, first: r.warnings[0] }) : t('c.ci.done', args));
    if (r.warnings.length) console.info(`Chop: not carried over from ${baseName(path)}:\n` + r.warnings.join('\n'));
    return id;
  } catch (e) {
    say(t('c.ci.fail', { err: String(e) }));
    void resync();
  }
  return null;
}

/** The factory instrument loading now (its kit id), for the preset chips. */
export const [kitLoading, setKitLoading] = createSignal<string | null>(null);

/** A "Start here" preset that plays a factory instrument (Felt Keys, Choir Ahh, Dusty Keys) on Chop channel `c`: the instrument
 *  rendered into the kits cache the first time (progress in the readout; edits go on meanwhile), loaded, and the preset's values
 *  with its zone map put on the channel as one undo step with its recordings (the old map's recordings nothing else plays leave
 *  in the same step). False when nothing changed (the reason is said). */
export async function chopKitPreset(c: Channel, i: number): Promise<boolean> {
  const cat = chopCatalog(S.catalog), k = cat ? kitOf(cat, i) : null;
  if (!cat || !k) return false;
  if (kitLoading()) { say(t('c.chop.kitWait')); return false; }
  const name = tName(cat.presets[i]?.name ?? k.name);
  setKitLoading(k.kit);
  try {
    say(t('c.chop.kitBusy', { name }));
    // the first use renders the instrument: outside the edit queue, so the song stays editable
    await be().chopKitPrepare(k.kit, (done, total) => say(t('c.chop.kitMaking', { name, pct: Math.round((100 * done) / Math.max(1, total)) })));
    const r = await enqueue(() => be().chopKitLoad(k.kit));
    // the recordings arrived with the engine's state; the edit below is the undo step that takes them
    await resync();
    if (!S.project.sources.some(s => s.id === r.sourceId) || !r.chop.multi) throw new Error('the recordings are missing');
    const now = chanById(c.id);
    if (!now || now.kind !== 'sample') throw new Error('the channel is gone');
    const next = withChopKitPreset(cat, now, i, r.chop.multi);
    if (!await commit([chanOp(next), ...droppedMapSources(now, next)], t('c.inst.preset', { inst: 'Chop', name }))) return false;
    say(t('c.chop.kitDone', { name, zones: r.zones }));
    return true;
  } catch (e) {
    say(t('c.chop.kitFail', { name, err: String(e) }));
    void resync();
    return false;
  } finally {
    setKitLoading(null);
  }
}

/** A SoundFont's presets as a menu: flat when few, else by bank and in runs of 16 programs. */
export function presetItems(list: SoundFontPreset[], pick: (index: number) => void): MenuItem[] {
  const item = (p: SoundFontPreset): MenuItem => ({ t: 'item', label: p.name || '—', kbd: `${p.bank}:${p.program}`, act: () => pick(p.index) });
  if (list.length <= 24) return list.map(item);
  const banks = [...new Set(list.map(p => p.bank))];
  const runs = (ps: SoundFontPreset[]): MenuItem[] => {
    if (ps.length <= 24) return ps.map(item);
    const out: MenuItem[] = [];
    for (let i = 0; i < ps.length; i += 16) {
      const run = ps.slice(i, i + 16);
      out.push({ t: 'sub', label: t('c.ci.programs', { from: run[0].program, to: run[run.length - 1].program }), items: run.map(item) });
    }
    return out;
  };
  if (banks.length === 1) return runs(list);
  return banks.map(b => ({ t: 'sub', label: t('c.ci.bank', { n: b }), items: runs(list.filter(p => p.bank === b)) }) as MenuItem);
}

/** Loads the instrument file at `path`: a SoundFont with several presets asks which first (a menu at `at`). */
export async function chopLoadPath(path: string, target: ChopTarget = {}, at?: { x: number; y: number }): Promise<Id | null> {
  if (!isSoundFont(path)) return chopImportPath(path, target);
  let list: SoundFontPreset[];
  try { list = await be().chopImportPresets(path); } catch (e) { say(t('c.ci.fail', { err: String(e) })); return null; }
  if (list.length <= 1) return chopImportPath(path, target, list[0]?.index);
  return new Promise(resolve => {
    const x = at?.x ?? Math.round(window.innerWidth / 2 - 120), y = at?.y ?? Math.round(window.innerHeight / 4);
    openMenu(x, y, [{ t: 'title', label: t('c.ci.presets'), detail: baseName(path) },
      ...presetItems(list, i => void chopImportPath(path, target, i).then(resolve))], 60 + Math.min(list.length, 24) * 26);
  });
}

/** "Load instrument…": the file dialog (SFZ, SoundFont, Decent Sampler), then the load. */
export async function chopLoadInstrument(target: ChopTarget = {}, at?: { x: number; y: number }): Promise<Id | null> {
  const path = await be().pickInstrumentFile();
  return path ? chopLoadPath(path, target, at) : null;
}

/** "Map a folder of samples…": the folder dialog, then the load (mapped by the files' names, or their pitch). */
export async function chopLoadFolder(target: ChopTarget = {}): Promise<Id | null> {
  const path = await be().pickFolder();
  return path ? chopImportPath(path, target) : null;
}

/** "Chop a sample…": one recording on a sampler channel with Chop on (Slice mode, the first preset). */
export async function chopFromSample(target: ChopTarget = {}): Promise<Id | null> {
  const cat = chopCatalog(S.catalog);
  if (!cat) return null;
  try {
    const path = (await be().pickAudioFiles())?.[0];
    if (!path) return null;
    // the channel made from it is the undo step
    const r = await be().importAudio({ paths: [path], step: false });
    const sid = r.sourceIds[0];
    if (sid != null && !S.project.sources.some(s => s.id === sid)) await resync();
    const src = S.project.sources.find(s => s.id === sid);
    if (!src) throw new Error(r.errors[0]?.error ?? 'the file did not load');
    const id = await place(withChopOn(cat, samplerChannel(allocId(), src)), target, t('c.ci.sampleUndo'));
    if (id != null) { selectChannel(id); say(t('c.chop.on')); }
    return id;
  } catch (e) { say(t('c.ci.fail', { err: String(e) })); }
  return null;
}

/** How a Chop channel is made from the add / Replace menus. */
export type ChopHow = 'file' | 'folder' | 'sample';
export function chopBy(how: ChopHow, target: ChopTarget = {}, at?: { x: number; y: number }): Promise<Id | null> {
  return how === 'file' ? chopLoadInstrument(target, at) : how === 'folder' ? chopLoadFolder(target) : chopFromSample(target);
}

/** The add / Replace menus' Chop entries (`go` runs one). */
export function chopMenuItems(go: (how: ChopHow) => void): MenuItem[] {
  return [
    { t: 'item', label: t('c.ci.file'), title: t('c.ci.fileTip'), act: () => go('file') },
    { t: 'item', label: t('c.ci.folder'), title: t('c.ci.folderTip'), act: () => go('folder') },
    { t: 'item', label: t('c.ci.sample'), title: t('c.ci.sampleTip'), act: () => go('sample') },
  ];
}

/** "Save as SFZ…": channel `c`'s Chop Multi written as an .sfz with a folder of its recordings beside it. */
export async function chopSaveSfz(c: Channel): Promise<boolean> {
  // with parts, the part the zone editor shows
  const n = partsOf(chopOf(c)).length, part = chopPartShown(c);
  const base = c.name.replace(/[\\/:*?"<>|]+/g, ' ').trim() || 'Chop';
  const path = await be().pickSfzSave((n > 1 ? `${base} part ${part + 1}` : base) + '.sfz');
  if (!path) return false;
  try {
    const r = await enqueue(() => be().chopExportSfz(c.id, path, part));
    say(t('c.ci.saved', { name: baseName(r.path), n: r.samples, folder: baseName(r.folder) }));
    return true;
  } catch (e) { say(t('c.ci.saveFail', { err: String(e) })); }
  return false;
}
