// The guided start: a first-run path from nothing to an exported beat, on the real editors.
// The user picks a genre; the Song Starter's recipe for it (state/starter.ts) supplies the
// sounds, the tempo, the key and — piece by piece — the parts the user does not write
// themselves. Every task is checked against the project itself (the notes in a pattern,
// the clips in the playlist), never against clicks, so undo, the CLI or a different way
// of doing the same thing all count. Leaving for the full studio keeps the project.
import { batch, createStore } from '../lib/reactive';
import type { Id, Note, Op, Pattern, Project } from '../api/types';
import { t, type TranslationKey } from '../lib/i18n';
import { be } from '../api/backend';
import { plain, S } from './store';
import { say, setU, U } from './ui';
import { acceptReply, commit, enqueue } from './edit';
import { afterProjectLoad, guardUnsaved, importStarterFiles, play, stop } from './actions';
import { projectId as projectInstanceId } from './keySuggest';
import { openRack, selectChannel, setCurPattern, setGuidePanes, setGuidePattern, setPatMode, setRackFilter } from './pattern';
import { scaleMask, snapNote } from '../lib/pitch';
import { laneUnitOf } from '../lib/pattern';
import { songKey } from './songKey';
import { DRUMS, laneClips, planLanes, starterPlan, starterStyle, STARTER_CANON_SEED, type KitName, type StarterId, type StarterPlan } from './starter';

export type GuideStage = 'drums' | 'melody' | 'arrange' | 'export';
export const GUIDE_STAGES: GuideStage[] = ['drums', 'melody', 'arrange', 'export'];

interface GuideState {
  open: boolean;
  /** null = the genre picker. */
  stage: GuideStage | null;
  genre: StarterId | null;
  busy: boolean;
  /** `bass` null: the 808 is a row of the beat (trap), written in the drum step. */
  pat: { drums: Id; bass: Id | null; chords: Id; melody: Id } | null;
  kit: Partial<Record<KitName, Id>>;
  melodyCh: Id | null;
  /** The user has played the step's part (its listening task): the drums once a note is in,
   *  the melody once it has its four notes. Any way of playing counts (Space, the button). */
  heard: { drums: boolean; melody: boolean };
  /** Where the export landed (the last stage's done state). */
  exported: string | null;
}

const fresh = (): GuideState => ({ open: false, stage: null, genre: null, busy: false, pat: null, kit: {}, melodyCh: null, heard: { drums: false, melody: false }, exported: null });
const [G, setG] = createStore<GuideState>(fresh());
export { G };
/** A step of the guide is on screen (not the genre picker): the studio's own chrome hides. */
export const guiding = () => G.open && G.stage != null;
// the guide's Channel Rack and Piano roll are docked into its frame, not floating windows
setGuidePanes(() => guiding());

/** While the guide is on, the melody it asks for is kept simple: its notes snap to the song's
 *  key and stay inside the backing's bars (no loop longer than the chords under it). The full
 *  studio has neither limit; the coach says so. */
export function melodyLimits(): { key: number; mask: number; end: number; bars: number } | null {
  if (!guiding() || !G.pat || G.pat.melody === G.pat.chords || !ours()) return null;
  const k = songKey(), back = patOf(S.project, G.pat.chords);
  if (!back) return null;
  return { key: k.root, mask: k.from === 'none' ? 0xfff : scaleMask(k.scale), end: back.len * 4, bars: Math.round(back.len / 4) };
}
/** `n` moved into the guide's limits: its key to the nearest one of the scale, its start and
 *  end inside the loop. */
export function fitMelodyNote(n: Note, lim: { key: number; mask: number; end: number }, root: number): Note {
  const p0 = n.p ?? root, p = snapNote(p0, lim.key, lim.mask);
  // a note that starts inside keeps its start and is cut at the end; one past the end comes back in
  const inside = n.step < lim.end;
  const len = inside ? Math.min(n.len, lim.end - n.step) : Math.min(n.len, lim.end);
  const step = inside ? n.step : lim.end - len;
  if (p === p0 && step === n.step && len === n.len) return n;
  return { ...n, step, len, ...(p !== p0 || n.p != null ? { p } : {}) };
}
setGuidePattern(pt => {
  const lim = pt.id === G.pat?.melody ? melodyLimits() : null;
  if (!lim) return pt;
  const roots = new Map((S.project.channels ?? []).map(c => [c.id, c.root]));
  const notes = pt.notes.map(n => fitMelodyNote(n, lim, roots.get(n.ch) ?? 60));
  const beats = lim.end / 4;
  // a channel loop longer than the backing is cut to it too (in its lane's own steps), or the
  // engine would grow the pattern back past the cap to hold it
  let loops = pt.channelLoops;
  for (const [k, l] of Object.entries(pt.channelLoops ?? {})) {
    const u = laneUnitOf(pt, Number(k)), most = Math.floor(lim.end / u + 1e-6);
    if (l * u > lim.end + 1e-6) loops = { ...loops, [k]: most };
  }
  return { ...pt, notes, ...(loops !== pt.channelLoops ? { channelLoops: loops } : {}), ...(pt.minLen != null && pt.minLen > beats ? { minLen: beats } : {}) };
});
/** The key a Piano roll audition of the guide's melody plays: the one the note is written at. */
export function guideKey(patId: Id, key: number): number {
  const lim = patId === G.pat?.melody ? melodyLimits() : null;
  return lim ? snapNote(key, lim.key, lim.mask) : key;
}
/** Bumped by every start and by leaving: a start that outlives it stops before touching anything. */
let startToken = 0;
/** The recipe's full parts for the open guide: the fills hand them out. */
let plan: StarterPlan | null = null;

/** The guide's own project is the one open (its drum pattern is there). */
const ours = () => G.pat != null && S.project.patterns.some(x => x.id === G.pat!.drums);
const patOf = (p: Project, id: Id | undefined): Pattern | undefined => p.patterns.find(x => x.id === id);

export function openGuide() {
  setG({ ...fresh(), open: true });
}
/** To the full studio, keeping whatever project is open. */
export function closeGuide() {
  startToken++;
  if (U.playing) void stop();
  setG('open', false);
  setRackFilter(null);
  plan = null;
}
/** Back to the genre picker (the project stays until a genre is picked). */
export function guideBackToPicker() { startToken++; if (U.playing) void stop(); setG({ stage: null }); }

/** BEAT: one-bar drums, the lanes' playlist clips laid over four bars, looped. */
const LOOP_BEATS = 16;

/** A fresh project for `genre`: its kit and instruments, tempo and key, a drum pattern
 *  with hats and snare and empty lanes, all in one undo step. */
export async function guideStart(genre: StarterId): Promise<boolean> {
  if (G.busy || U.openingProject) return false;
  setG('busy', true);
  const token = ++startToken;
  const live = () => token === startToken && G.open;
  try {
    if (!(await guardUnsaved(t('d.act.guard.new'))) || !live()) return false;
    if (U.playing) await stop();
    acceptReply(await enqueue(() => be().projectNew(false)));
    afterProjectLoad();
    const mine = projectInstanceId();
    const src = await importStarterFiles(genre);
    if (!src || projectInstanceId() !== mine || !live()) return false;
    const p = starterPlan(S.project, genre, STARTER_CANON_SEED, src, starterStyle(genre).drumLoop ?? 1);
    // A real backing on the first click. Leave the kick, clap and bass for the player.
    const hits = p.drums.notes.filter(n => n.ch === p.kit.Hat || n.ch === p.kit.Snare);
    const pats = planLanes(p).map(pt => ({ ...pt, notes: pt.id === p.drums.id ? hits : [] }));
    const ops: Op[] = [
      ...p.setup,
      ...pats.map(pt => ({ op: 'putPattern', pattern: pt } as Op)),
      laneClips(pats, LOOP_BEATS),
      { op: 'setLoop', loop: { a: 0, b: LOOP_BEATS } },
    ];
    if (!(await commit(ops, t('g.created'), { guard: () => projectInstanceId() === mine && live(), ifRevision: S.revision })) || !live()) return false;
    plan = p;
    batch(() => {
      setG({ genre, stage: 'drums', kit: p.kit, melodyCh: p.ch.melody, heard: { drums: false, melody: false }, exported: null,
        pat: { drums: p.drums.id, bass: p.bass?.id ?? null, chords: p.chords.id, melody: p.melody?.id ?? p.chords.id } });
      setPatMode(false);
      setCurPattern(p.drums.id, true);
    });
    const first = p.kit.Kick;
    if (first != null) selectChannel(first);
    setRackFilter(DRUMS); // the drum step shows the kit only
    openRack(); // the rack renders while it has a window, docked here into the guide
    return true;
  } catch (e) { say(t('d.act.newfail', { err: String(e) })); return false; }
  finally { setG('busy', false); }
}

/** Starts or stops the song (the guide's loop). */
export function guidePlay() {
  if (U.playing) { void stop(); return; }
  void play(G.stage === 'arrange' || G.stage === 'export' ? 0 : U.start);
}

/** Playback started (Guide.tsx watches the transport): the open step's part counts as heard
 *  when there is something of it to hear. */
export function guideHeard() {
  if (!G.open || !G.pat || !ours()) return;
  const st = G.stage;
  if (st === 'drums' && patOf(S.project, G.pat.drums)?.notes.some(n => n.ch === G.kit.Kick && !n.muted)) setG('heard', 'drums', true);
  if (st === 'melody' && melodyNotes().length >= 4) setG('heard', 'melody', true);
}
const melodyNotes = () => patOf(S.project, G.pat!.melody)?.notes.filter(n => n.ch === G.melodyCh) ?? [];

/** The guide's steps of `stage` are all done. */
export function stageDone(stage: GuideStage): boolean { return tasks(stage).every(x => x.done); }

export function goStage(stage: GuideStage) {
  if (!ours()) return;
  if (stage === 'melody') void ensureBacking();
  if (stage === 'arrange') void commit([{ op: 'setLoop', loop: null }], t('g.loopOff'));
  if (stage === 'drums' || stage === 'melody') {
    if (!S.project.loop) void commit([{ op: 'setLoop', loop: { a: 0, b: LOOP_BEATS } }], t('g.loopOn'));
  }
  setG('stage', stage);
  if (stage === 'drums') { setCurPattern(G.pat!.drums, true); setRackFilter(DRUMS); openRack(); }
  else setRackFilter(null);
  if (stage === 'melody') {
    setCurPattern(G.pat!.melody, true);
    if (G.melodyCh != null) selectChannel(G.melodyCh);
    // the roll draws while it has a window; the guide docks it into its own frame
    if (!U.rollWin) setU('rollWin', { x: 0, y: 0, w: 960, h: 600, z: U.zTop + 1 });
  }
  // the playlist paints the picked block: start with the drums, not the fresh project's empty pattern
  if (stage === 'arrange') setCurPattern(G.pat!.drums, true);
}

/** The melody step's backing: chords and bass from the recipe (once — the user's own edits
 *  to them stay). */
async function ensureBacking() {
  if (!plan || !G.pat) return;
  const p = S.project;
  const ops: Op[] = [];
  if (!patOf(p, G.pat.chords)?.notes.length) ops.push({ op: 'putPattern', pattern: plan.chords });
  if (plan.bass && !patOf(p, plan.bass.id)?.notes.length) ops.push({ op: 'putPattern', pattern: plan.bass });
  if (ops.length) await commit(ops, t('g.backing'));
}

/** The instruments the guide wrote under the melody (the chords, a bass lane), by name: the
 *  coach says what was added for the user, so nothing plays that they did not hear about. */
export function backingNames(): string[] {
  if (!G.pat || !ours()) return [];
  const ids = [G.pat.chords, ...(G.pat.bass != null ? [G.pat.bass] : [])].filter(id => id !== G.pat!.melody);
  const chs = new Set(ids.flatMap(id => patOf(S.project, id)?.notes.map(n => n.ch) ?? []));
  return (S.project.channels ?? []).filter(c => chs.has(c.id)).map(c => c.name);
}

/** "Fill it for me": the recipe's version of the stage's part, replacing the user's. The
 *  melody and the 808 stay the user's own: the fill writes the drums around them. */
export async function guideFill(stage: GuideStage) {
  if (!plan || !ours()) return;
  if (stage === 'drums') {
    const ch808 = G.kit['808'];
    const current = patOf(S.project, plan.drums.id);
    if (!current) return;
    const missing = plan.drums.notes.filter(n => n.ch !== ch808 && !current.notes.some(m => m.ch === n.ch && m.step === n.step));
    await commit([{ op: 'putPattern', pattern: { ...plain(current), notes: [...plain(current.notes), ...missing] } }], t('g.fillDrums'));
  }
  if (stage === 'arrange') await commit(arrangement(), t('g.fillArrange'));
}

/** Clears the stage's part (the drum pattern, the melody). */
export async function guideClear(stage: GuideStage) {
  if (!G.pat || !ours()) return;
  const id = stage === 'drums' ? G.pat.drums : stage === 'melody' ? G.pat.melody : null;
  const pt = id != null ? patOf(S.project, id) : undefined;
  if (pt) await commit([{ op: 'putPattern', pattern: { ...plain(pt), notes: [] } }], t('g.cleared'));
}

/** A 14-bar song from the lanes: a 4-bar intro without drums and bass, the full loop, a
 *  2-bar breakdown of chords alone, the full loop again. */
function arrangement(): Op[] {
  const g = G.pat!;
  // the playlist rows, in the order the start laid them (a style without a bass lane closes up)
  const rows = [g.drums, ...(g.bass != null ? [g.bass] : []), g.chords, g.melody].map(id => patOf(S.project, id) ?? null);
  const only = (...ids: Id[]) => rows.map(pt => (pt && ids.includes(pt.id) ? pt : null));
  const del = S.project.clips.filter(c => c.kind === 'pat' && rows.some(pt => pt?.id === c.ref)).map(c => c.id);
  return [
    ...(del.length ? [{ op: 'removeClips', ids: del } as Op] : []),
    laneClips(only(g.chords, g.melody), 16, 0),
    laneClips(rows, 16, 16),
    laneClips(only(g.chords), 8, 32),
    laneClips(rows, 16, 40),
  ];
}

export interface GuideTask {
  id: string;
  label: string;
  done: boolean;
  /** Drum hints: the channel and the 0-based steps still to click. */
  hint?: { ch: Id; steps: number[] };
}

/** The steps a drum task asks for: the recipe's, but a busy hat line (rolls, skips) is
 *  taught as the hits on its eighths — the fill adds the rest. */
const teachSteps = (kit: KitName, steps: number[], loop: number) =>
  kit === 'Hat' && steps.length > 8 * loop ? steps.filter(st => st % 2 === 0) : steps;
const KIT_KEY: Partial<Record<KitName, string>> = { Kick: 'kick', Snare: 'snare', Clap: 'clap', Hat: 'hat', '808': '808' };
const stepsText = (steps: number[]) => steps.map(s => s + 1).join(' · ');

/** The tasks of `stage`, each checked against the project. */
export function tasks(stage: GuideStage): GuideTask[] {
  if (!G.genre || !G.pat) return [];
  const style = starterStyle(G.genre);
  const p = S.project;
  if (stage === 'drums') {
    const pt = patOf(p, G.pat.drums);
    const loop = style.drumLoop ?? 1;
    // in the rack's own row order, so the checklist reads top to bottom like the rows
    const row = (k: KitName) => (p.channels ?? []).findIndex(c => c.id === G.kit[k]);
    const teach = style.drums.filter(v => KIT_KEY[v.kit]).sort((a, b) => row(a.kit) - row(b.kit));
    const out: GuideTask[] = teach.map(v => {
      const ch = G.kit[v.kit]!;
      const have = new Set((pt?.notes ?? []).filter(n => !n.muted && n.ch === ch && n.step < 16 * loop).map(n => Math.round(n.step)));
      const want = teachSteps(v.kit, v.steps, loop);
      const left = want.filter(s => !have.has(s));
      const name = t(`g.kit.${KIT_KEY[v.kit]}` as TranslationKey);
      // the 808 is the bass: it lands with the kick, so the step says so
      const remaining = left.length ? left : want;
      const label = v.kit === '808' ? t('g.t.808', { steps: stepsText(remaining) })
        : left.length === want.length && want.length === 8 * loop && want.every((s, k) => s === k * 2) ? t('g.t.drumEighths', { name, last: 16 * loop - 1 })
        : remaining.length === 1 ? t('g.t.drumOne', { name, step: remaining[0] + 1 }) : t('g.t.drum', { name, steps: stepsText(remaining) });
      return { id: v.kit, label, done: left.length === 0, hint: { ch, steps: left } };
    // The starter backing earns no progress. If deleted, teach the missing hits too.
    }).filter(task => !task.done || (task.id !== 'Snare' && task.id !== 'Hat'));
    out.push({ id: 'listen', label: t('g.t.listen'), done: G.heard.drums });
    return out;
  }
  if (stage === 'melody') {
    const mel = melodyNotes();
    const pitches = new Set(mel.map(n => n.p));
    return [
      { id: 'notes', label: t('g.t.notes'), done: mel.length >= 4 },
      { id: 'pitches', label: t('g.t.pitches'), done: pitches.size >= 3 },
      { id: 'listen', label: t('g.t.listenMelody'), done: G.heard.melody },
    ];
  }
  if (stage === 'arrange') {
    const ours_ = new Set(Object.values(G.pat));
    const clips = p.clips.filter(c => c.kind === 'pat' && ours_.has(c.ref));
    const end = clips.reduce((m, c) => Math.max(m, c.start + c.len), 0);
    const drumsAt = clips.filter(c => c.ref === G.pat!.drums);
    // a bar where something plays but the drums do not: an intro or a breakdown
    const bars = Math.ceil(end / 4);
    let breathe = false;
    for (let b = 0; b < bars && !breathe; b++) {
      const at = b * 4 + 0.5;
      const playing = clips.some(c => c.start <= at && at < c.start + c.len);
      const drums = drumsAt.some(c => c.start <= at && at < c.start + c.len);
      if (playing && !drums) breathe = true;
    }
    return [
      { id: 'length', label: t('g.t.length'), done: end >= 32 },
      { id: 'breathe', label: t('g.t.breathe'), done: breathe },
    ];
  }
  return [{ id: 'export', label: t('g.t.export'), done: G.exported != null }];
}

/** The export finished (Export.tsx): the guide's last task. */
export function guideExported(path: string, format: string) { if (G.open && format === 'mp3') setG('exported', path); }

/** The rack's hint cells while the drum step is open: the current task's row only, so one
 *  thing glows at a time. */
export function rackHints(patId: Id): Map<Id, number[]> | null {
  if (!G.open || G.stage !== 'drums' || !G.pat || patId !== G.pat.drums || !ours()) return null;
  const cur = tasks('drums').find(x => !x.done && x.hint);
  return cur?.hint ? new Map([[cur.hint.ch, cur.hint.steps]]) : null;
}

/** Where the Piano roll centres an empty channel: the guided melody's register (the recipe's
 *  melody notes), so the user draws where the tune sits rather than at the sample's root. */
export function rollCentreHint(ch: Id): number | null {
  if (!G.open || G.stage !== 'melody' || ch !== G.melodyCh || !plan?.melody) return null;
  const ps = plan.melody.notes.flatMap(n => (n.p != null ? [n.p] : []));
  return ps.length ? (Math.min(...ps) + Math.max(...ps)) / 2 : null;
}
