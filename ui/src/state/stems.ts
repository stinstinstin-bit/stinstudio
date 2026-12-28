// "Extract stems" (FL's *Extract stems from sample*): the dialog's open clip, the one job that may run
// (model download, then the separation, in the background while the musician keeps working) and its
// last error. The job is not queued behind edits (`enqueue`): it takes minutes and edits must go on.
import { FAMILY } from '../lib/color';
import { createStore } from '../lib/reactive';
import { be } from '../api/backend';
import { ERR_NO_STEM_MODEL } from '../api/errors';
import type { Id, StemId, SongMap, StemModelStatus, StemsProgress } from '../api/types';
import { t } from '../lib/i18n';
import { endWheelGestures, enqueue, resync } from './edit';
import { S } from './store';
import { say, setU, U } from './ui';

export const STEM_IDS: StemId[] = ['drums', 'bass', 'other', 'vocals'];
/** The colours the engine gives each stem's track (app/src/stems_actions.rs `STEMS`). */
export const STEM_COLORS: Record<StemId, string> = { drums: FAMILY.drums, bass: FAMILY.bass, other: FAMILY.melodic, vocals: FAMILY.vocals };

export type StemsStage = 'download' | StemsProgress['stage'];
export interface StemsJob { clipId: Id; name: string; stems: StemId[]; stage: StemsStage; frac: number }

interface StemsState {
  /** The clip whose dialog is open (`null` = closed; a running job then shows as a chip). */
  win: Id | null;
  job: StemsJob | null;
  /** Why the last job for `errorClip` failed (shown in its dialog). */
  error: string | null;
  errorClip: Id | null;
  model: StemModelStatus | null;
  /** The stems ticked in the dialog (kept between uses, like FL). */
  picked: StemId[];
  /** "Map it out": the notes, tempo, key and sections too. */
  map: boolean;
  /** The section finder still to download (`null` = there, or not known). */
  sectionBytes: number | null;
}

const [st, setSt] = createStore<StemsState>({ win: null, job: null, error: null, errorClip: null, model: null, picked: [...STEM_IDS], map: false, sectionBytes: null });
export const STEMS = st;

export function refreshStemModel() {
  be().stemsModelStatus().then(m => setSt('model', m)).catch(() => {});
  be().structureModelStatus().then(m => setSt('sectionBytes', m.installed ? null : m.bytes)).catch(() => {});
}

/** "Map it out": the same window with everything ticked. */
export function openMap(clipId: Id) {
  setSt({ map: true, picked: [...STEM_IDS] });
  openStems(clipId);
}
/** From the File menu: the selected audio clip, else the longest one (the song). */
export function mapSong() {
  const audio = S.project.clips.filter(c => c.kind === 'audio');
  const c = audio.find(x => U.sel.includes(x.id)) ?? audio.reduce<typeof audio[number] | undefined>((a, b) => (a && a.len >= b.len ? a : b), undefined);
  if (c) openMap(c.id); else say(t('d.map.noSong'));
}
export const toggleMap = () => setSt('map', m => !m);
/** What the first use still has to download. */
export const stemsDownload = () => (st.model && !st.model.installed ? st.model.bytes : 0) + (st.map ? st.sectionBytes ?? 0 : 0);

function mapped(m: SongMap): string {
  const notes = m.parts.reduce((n, p) => n + p.notes, 0), unsure = m.parts.reduce((n, p) => n + p.unsure, 0);
  const about = [fmtBpm(m.bpm), m.key ? KEYS[m.key.root] + ' ' + t(m.key.minor ? 'd.map.minor' : 'd.map.major') : ''].filter(Boolean).join(', ');
  return t('d.map.done', { about, notes }) + (unsure ? ' ' + t('d.map.unsure', { n: unsure }) : '');
}
const KEYS = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
const fmtBpm = (b: number) => `${Math.round(b * 10) / 10} BPM`;

export function openStems(clipId: Id) {
  setSt({ win: clipId, ...(st.errorClip !== clipId ? { error: null, errorClip: null } : {}) });
  refreshStemModel();
}
/** Hides the dialog; a running job goes on (its chip brings the dialog back). */
export const closeStems = () => setSt('win', null);
export const toggleStem = (s: StemId) => setSt('picked', p => (p.includes(s) ? p.filter(x => x !== s) : STEM_IDS.filter(x => x === s || p.includes(x))));
export const cancelStems = () => { void be().stemsCancel(); };

const sourceName = (clipId: Id) => {
  const c = S.project.clips.find(x => x.id === clipId);
  return S.project.sources.find(s => s.id === c?.ref)?.name ?? '';
};

/** Downloads the model when it is missing, then separates `clipId` into the ticked stems. */
export async function runStems(clipId: Id) {
  if (st.job) return;
  const stems = STEM_IDS.filter(s => st.picked.includes(s));
  if (!stems.length) return;
  const name = sourceName(clipId);
  const needModel = !st.model?.installed, map = st.map, needSections = map && st.sectionBytes != null;
  setSt({ job: { clipId, name, stems, stage: needModel || needSections ? 'download' : 'prepare', frac: 0 }, error: null, errorClip: null });
  const offP = be().on('stems-progress', p => { if (st.job?.clipId === p.clipId) setSt('job', { stage: p.stage, frac: p.frac }); });
  const offM = be().on('model-progress', p => { if (st.job?.stage === 'download' && p.total > 0) setSt('job', 'frac', p.done / p.total); });
  const fail = (msg: string) => {
    setSt({ error: msg, errorClip: clipId, win: clipId });
    say(t('d.stems.say.fail', { err: msg }));
  };
  try {
    if (needModel) {
      let m;
      try { m = await be().stemsModelInstall(); } catch (e) { fail(t('d.stems.err.download', { err: String((e as Error)?.message ?? e) })); return; }
      if ('cancelled' in m) { say(t('d.stems.say.cancelled')); return; }
      setSt('model', m);
      setSt('job', { stage: 'prepare', frac: 0 });
    }
    if (needSections) {
      // without it the song is mapped all the same, only the sections are left out
      try { await be().structureModelInstall(); setSt('sectionBytes', null); } catch (e) { say(t('d.stems.err.download', { err: String((e as Error)?.message ?? e) })); }
      setSt('job', { stage: 'prepare', frac: 0 });
    }
    // the engine reads the clip as it is: edits made so far must have reached it
    endWheelGestures();
    await enqueue(async () => {});
    const r = await be().extractStems(clipId, stems, map);
    if ('cancelled' in r) { say(t('d.stems.say.cancelled')); return; }
    await enqueue(async () => {});
    await resync();
    setU('sel', r.clipIds);
    if (st.win === clipId) setSt('win', null);
    if (r.map && 'parts' in r.map) say(mapped(r.map));
    else if (map) say(r.map ? t('d.map.failed', { err: r.map.error }) : t('d.map.stopped'));
    else say(r.clipIds.length === 1 ? t('d.stems.say.done1', { name }) : t('d.stems.say.done', { n: r.clipIds.length, name }));
  } catch (e) {
    const msg = String((e as Error)?.message ?? e);
    if (msg.startsWith(ERR_NO_STEM_MODEL)) refreshStemModel();
    fail(msg.replace(ERR_NO_STEM_MODEL, '').trim());
    void resync();
  } finally {
    setSt('job', null);
    void offP.then(f => f());
    void offM.then(f => f());
  }
}

/** A length of audio: "0:12", "3:24". */
export function fmtSpan(s: number): string {
  const all = Math.max(0, Math.round(s)), m = Math.floor(all / 60);
  return `${m}:${String(all % 60).padStart(2, '0')}`;
}
/** A wait: "20 s", "2 min". */
export const fmtEta = (s: number) => (s < 60 ? Math.max(5, Math.round(s / 5) * 5) + ' s' : Math.round(s / 60) + ' min');
/** Measured on a 6-core desktop CPU: ~0.38 s per second of audio plus the model load; slower machines take longer. */
export const stemsEta = (audioS: number) => 2 + (audioS + 6) * 0.4;
