// The one-click tools of the time selection and the track menu, committed (lib/timelineTools makes the ops).
import type { Id, Op } from '../api/types';
import { t } from '../lib/i18n';
import { FACTORY_FILES, libPath } from '../lib/factory';
import { trackInstrument } from '../lib/instrumentTracks';
import { keystoneCatalog, keystoneFamilies } from '../lib/keystone';
import { barBeatsAt, compiledSig, snapToBar } from '../lib/signatures';
import { isHitChannel, LaneGesture } from '../lib/timelineNotes';
import { clearTime } from '../lib/timeRange';
import { newClip, TOTAL } from '../lib/clipOps';
import { applyAll } from '../lib/applyOps';
import { endingAt, highPassSweep, type LineKind, reversedSub, rollHits, snareTrack, subSource, type ToolResult, trackLine } from '../lib/timelineTools';
import { shiftTakesOpen } from './ui';
import { commit } from './edit';
import { chanById, importSources } from './pattern';
import { allocId, rawOf, S } from './store';
import { selectTime } from './timeSel';
import { say, setU, U } from './ui';

/** Commits what a tool made and shows it: selected, its track on screen. */
function show(r: ToolResult, label: string, done: string) {
  const ids = S.project.tracks.map(x => x.id), n = ids.length;
  if (r.ops.length) void commit(r.ops, label);
  if (S.project.tracks.length > n) shiftTakesOpen(ids, r.track, S.project.tracks[S.project.tracks.length - 1].id);
  selectTime(null);
  setU('sel', r.sel);
  say(done);
}
/** The loop, else four bars from the start marker: where a line goes when no time is selected. */
const region = (): { a: number; b: number } => {
  const s = U.timeSel, l = S.project.loop;
  return s ? { a: s.a, b: s.b } : l ? { a: l.a, b: l.b } : { a: Math.max(0, U.start), b: Math.min(TOTAL, Math.max(0, U.start) + 16) };
};

export function drawTrackLine(ti: number, kind: LineKind) {
  const cat = S.catalog; if (!cat || !S.project.tracks[ti]) return;
  const { a, b } = region(), name = S.project.tracks[ti].name;
  show(trackLine(rawOf(S.project), cat, ti, kind, a, b, allocId), t('a.tt.line'), t('a.tt.lineSay', { name }));
}

export function sweepSelection() {
  const r = U.timeSel, cat = S.catalog; if (!r || !cat) return;
  show(highPassSweep(rawOf(S.project), cat, r.t0, r.a, r.b, allocId), t('a.tt.sweep'), t('a.tt.sweepSay', { name: S.project.tracks[r.t0].name }));
}

const file = (name: string) => FACTORY_FILES.find(f => f.name === name);
async function factorySource(name: string): Promise<Id | null> {
  const f = file(name); if (!f) return null;
  const [id] = await importSources([{ path: libPath(f.file), name: f.name, root: f.root } as Parameters<typeof importSources>[0][number]]);
  return id ?? null;
}

export async function reverseSubSelection() {
  const r = U.timeSel; if (!r) return;
  try {
    const have = subSource(rawOf(S.project));
    let src = have?.source, root = have?.root ?? 24;
    if (!src) {
      const id = await factorySource('808 Sub Pure');
      src = S.project.sources.find(s => s.id === id); root = file('808 Sub Pure')?.root ?? 24;
    }
    if (!src) return;
    show(reversedSub(rawOf(S.project), src, root, have?.ch ?? null, r.a, r.b, r.t1, allocId), t('a.tt.revSub'), t('a.tt.revSubSay'));
  } catch (e) { say(t('b.st.samplerErr', { err: String(e) })); }
}

const barAt = (beat: number) => {
  const sig = compiledSig(S.project.sigPoints), len = barBeatsAt(sig, beat + 1e-6);
  const start = snapToBar(sig, Math.max(0, beat - len / 2 + 1e-6));
  return { start: Math.min(start, beat), len };
};

/** A build-up over the selection: a snare roll on the song's snare track, and a riser that ends on the drop. */
export async function buildSelection() {
  const r = U.timeSel; if (!r) return;
  try {
    // the longest swell that fits the time selected
    const secs = (r.b - r.a) * 60 / S.project.bpm;
    const riser = await factorySource(secs >= 6 ? 'Cymbal Swell Long' : secs >= 4 ? 'Cymbal Swell' : 'Drone Riser'), p = rawOf(S.project), ops: Op[] = [], sel: Id[] = [];
    const si = snareTrack(p), ch = si >= 0 ? trackInstrument(p, si) : undefined;
    if (ch != null) {
      ops.push(...clearTime(p, { ...r, t0: si, t1: si }, allocId));
      const q = ops.length ? applyAll(p, ops) : p;
      ops.push(...new LaneGesture(q, si, barAt, allocId).ops({ add: rollHits(r.b - r.a).map(h => ({ beat: r.a + h.beat, len: 0.125, note: { ch, v: h.v } })) }));
    }
    const q = ops.length ? applyAll(p, ops) : p, src = S.project.sources.find(s => s.id === riser);
    let track = si;
    if (src) { const e = endingAt(q, src, t('a.tt.riserTrack'), r.a, r.b, r.t1, allocId); ops.push(...e.ops); sel.push(...e.sel); track = e.track; }
    if (!ops.length) return;
    show({ ops, sel, track }, t('a.tt.build'), t(ch != null ? 'a.tt.buildSay' : 'a.tt.buildNoSnare'));
  } catch (e) { say(t('b.st.samplerErr', { err: String(e) })); }
}

/** Whether the selection's first track plays a sound a bassline can be written for. */
export const bassTarget = (): Id | null => {
  const r = U.timeSel, ch = r && trackInstrument(S.project, r.t0), c = ch != null ? chanById(ch) : undefined;
  return c && !isHitChannel(rawOf(S.project), c) ? c.id : null;
};
/** The bassline styles, one per family of Keystone. */
export const bassStyles = (): { i: number; name: string }[] => {
  const cat = keystoneCatalog(S.catalog);
  return cat ? keystoneFamilies(cat).map(g => ({ i: g.styles[0].i, name: g.family })) : [];
};
/** A bassline in the song's key over the selection, as notes on its track. Every press writes another one. */
export async function basslineSelection(style: number) {
  const r = U.timeSel, ch = bassTarget(); if (!r || ch == null) return;
  const p = rawOf(S.project), pat = allocId(), clip = newClip(allocId(), r.t0, r.a, r.b - r.a, 'pat', pat);
  const bars = Math.max(1, Math.min(8, Math.ceil((r.b - r.a) / 4))), had = p.stin?.keystone?.[String(ch)];
  await commit([
    ...clearTime(p, { ...r, t1: r.t0 }, allocId),
    { op: 'keystoneStyle', chanId: ch, style, part: 0, seed: 1 + Math.floor(Math.random() * 9999) },
    { op: 'keystoneNotes', chanId: ch, patternId: pat, bars },
    { op: 'markClipPatterns', ids: [pat] },
    { op: 'putClips', clips: [clip] },
    ...(had ? [{ op: 'putKeystone', chanId: ch, keystone: JSON.parse(JSON.stringify(had)) } as Op] : []),
  ], t('a.tt.bass'));
  say(t('a.tt.bassSay'));
}
