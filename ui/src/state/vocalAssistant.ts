// Project-aware local vocal-preset planner. Text is deliberately bounded to
// editable original sound recipes; the engine measures audio before a plan is
// applied. No capture, network, paid API, or automatic playback.
import type { AutoVocalPlan, Fx, Id, Insert, Op, PlannedFx } from '../api/types';
import { be } from '../api/backend';
import { clamp } from '../lib/format';
import { defaultParams } from '../lib/presets';
import { enqueue, projectRevision, replacedAtOf, resync } from './edit';
import { allocId, plain, S } from './store';
import { U } from './ui';
import { asLyricTune, isVocalTuner, sectionFx, VOCAL_PRESETS, type VocalPreset } from './vocalChain';
import { vocalTarget } from './vocalRec';

export interface VocalSuggestion {
  preset: VocalPreset; plan: AutoVocalPlan; trackId: Id; trackName: string;
  insertId: Id; clipId: Id; revision: number; projectAt: number | undefined;
  multipleTakes: boolean;
}
const norm = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim();
export function styleForQuery(query: string): VocalPreset | null {
  const q = ` ${norm(query)} `;
  const has = (s: string) => q.includes(` ${norm(s)} `);
  const p = VOCAL_PRESETS.find(p => has(p.name) || (p.aliases ?? []).some(has));
  if (p) return p;
  const id = has('2hollis') || has('2 hollis') || has('hyperpop') || has('futuristic vocal') ? 'digital-halo'
    : has('juice wrld') || has('melodic emo rap') ? 'cry'
    : has('autumn') || has('melodic underground rap') ? 'silk'
    : has('natural') || has('radio clean') ? 'radio' : null;
  return VOCAL_PRESETS.find(p => p.id === id) ?? null;
}
export function refineSuggestion(s: VocalSuggestion, command: string): VocalSuggestion | null {
  const q = norm(command), p = s.preset, t = { ...p.tune }, r = p.space && { ...p.space };
  let preset: VocalPreset;
  if (/^(more robotic|more robot|harder tuning)$/.test(q)) {
    preset = { ...p, tune: { ...t, 'tune.speed': 0, 'tune.amount': 100, 'tune.flex': 0, 'tune.humanize': 0, 'tune.flavour': 1, 'tune.character': 1, 'tune.vibrato': 0 } };
  } else if (/^(less robotic|more natural|gentler tuning)$/.test(q)) {
    preset = { ...p, tune: { ...t, 'tune.speed': 45, 'tune.amount': 65, 'tune.flex': 35, 'tune.humanize': 25, 'tune.flavour': 0, 'tune.character': 0, 'tune.vibrato': 0 } };
  } else if (/^(less reverb|drier|more reverb)$/.test(q) && r) {
    preset = { ...p, space: { ...r, mix: clamp((r.mix ?? 0) + (q === 'more reverb' ? 5 : -5), 0, 35) } };
  } else return null;
  return { ...s, preset };
}
function targetMatches(s: VocalSuggestion): boolean {
  const v = vocalTarget(S.project);
  const track = S.project.tracks.findIndex(t => t.id === s.trackId);
  return !!v && track >= 0 && v.track.id === s.trackId && v.insert.id === s.insertId &&
    S.project.tracks.filter(t => t.insert === s.insertId).length === 1 && !S.project.channels?.some(c => c.insert === s.insertId) &&
    !S.project.clips.some(c => c.track !== track && c.insert === s.insertId) &&
    S.project.clips.some(c => c.id === s.clipId && c.track === track && c.kind === 'audio' && (c.insert ?? s.insertId) === s.insertId) &&
    s.projectAt === replacedAtOf() && s.revision === projectRevision();
}
export async function suggestVocal(query: string): Promise<VocalSuggestion> {
  const preset = styleForQuery(query); if (!preset) throw Error('Describe a supported sound, such as futuristic electronic, melodic rap or Radio Clean.');
  const v = vocalTarget(S.project); if (!v || !v.sung) throw Error('Select a recorded vocal first.');
  if (S.project.tracks.filter(t => t.insert === v.insert.id).length !== 1 || S.project.channels?.some(c => c.insert === v.insert.id)) throw Error('Give the selected vocal its own mixer insert first.');
  const track = S.project.tracks.findIndex(t => t.id === v.track.id);
  const clips = S.project.clips.filter(c => c.track === track && c.kind === 'audio');
  const selected = clips.filter(c => U.sel.includes(c.id));
  if (selected.length > 1) throw Error('Select one vocal take to fit.');
  const clip = selected[0] ?? [...clips].sort((a,b) => (b.len ?? 0) - (a.len ?? 0))[0];
  if (!clip) throw Error('Select an audio take, not an unflattened comp.');
  if ((clip.insert ?? v.insert.id) !== v.insert.id || S.project.clips.some(c => c.track !== track && c.insert === v.insert.id)) throw Error('The vocal audio must route to its own insert.');
  const bound = { preset, trackId: v.track.id, trackName: v.track.name, insertId: v.insert.id, clipId: clip.id,
    revision: projectRevision(), projectAt: replacedAtOf(), multipleTakes: clips.length > 1 };
  const plan = await enqueue(() => be().autoVocalPlan({ clipId: clip.id, style: 'natural', bakeRider: false }));
  const suggestion = { ...bound, plan };
  if (!targetMatches(suggestion)) throw Error('The project or selected vocal changed. Plan again.');
  return suggestion;
}
function fxFrom(stage: PlannedFx, id: Id): Fx {
  return { id, type: stage.type, params: { ...defaultParams(S.catalog!, stage.type), ...stage.params }, bypass: !stage.enabled, mix: stage.mix, preset: null };
}
/** Build one undoable edit, retaining unrelated effects and all audio sources.
 * The analyzer owns cleanup/dynamics; only intentional creative treatments
 * are overlaid. A weak key never forces pitch correction. */
export function styleOps(s: VocalSuggestion, insert: Insert): Op[] {
  if (!S.catalog) return [];
  const plan = s.plan, style = s.preset, ops: Op[] = [], chain: Fx[] = [];
  const proposedTune = plan.chain.find(f => f.type === 'tune');
  const existing = insert.fx.find(f => isVocalTuner(f) && !f.bypass);
  const retainTune = !!existing && !!style.tune && !proposedTune?.enabled;
  const controlled = new Set<string>([...plan.chain.map(f => f.type), 'eq','sat','chorus','delay','reverb']);
  for (const f of insert.fx) {
    if (isVocalTuner(f)) { if (retainTune && f.id === existing!.id) continue; ops.push({ op: 'removeFx', fxId: f.id }); }
    else if (f.type === 'lyric' ? f.params.mode === 4 : controlled.has(f.type)) ops.push({ op: 'removeFx', fxId: f.id });
  }
  let limit: Fx | undefined;
  for (const stage of plan.chain) {
    if (stage.type === 'tune') {
      if (retainTune || !style.tune) continue;
      const tune = asLyricTune(fxFrom(stage, allocId()));
      chain.push({ ...tune, params: { ...tune.params, ...style.tune }, bypass: !stage.enabled });
    } else if (stage.type === 'reverb') continue;
    else if (stage.type === 'limit') {
      limit = fxFrom(stage, allocId());
      const transparent = plan.chain.some(f => f.type === 'lyric' && f.params.mode === 4) && plan.chain.some(f => f.type === 'fet' && !f.enabled);
      const headroom = transparent ? clamp((stage.params.ceil ?? -1.5) + 4 - plan.stages.truePeakAfterDbtp, 0, 24) : 24;
      const makeup = Math.round(clamp(plan.trackGainDb ?? -18 - plan.stages.lufsAfter, 0, headroom) * 10) / 10;
      limit.params.gain = clamp((limit.params.gain ?? 0) + makeup, 0, 24);
    } else chain.push(fxFrom(stage, allocId()));
  }
  for (const section of ['clarity','dirt','double','echo','space'] as const) {
    const c = sectionFx(style, section, allocId());
    if (c) { if (section === 'clarity') c.params.out = 0; chain.push(c); }
  }
  if (limit) chain.push(limit);
  // All required cleanup goes first; unrelated user effects are retained in
  // their original relative order after it. The final limiter stays last.
  let at = 0;
  while (at < chain.length && (chain[at].type === 'gate' || (chain[at].type === 'lyric' && chain[at].params.mode === 4))) {
    ops.push({ op:'putFx', insertId: insert.id, fx: chain[at], index: at }); at++;
  }
  for (const f of chain.slice(at)) ops.push({ op:'putFx', insertId: insert.id, fx:f });
  return ops;
}
export async function applyVocalSuggestion(s: VocalSuggestion): Promise<boolean> {
  try {
    const applied = await enqueue(async () => {
      if (!targetMatches(s)) return false;
      const live = await be().getState();
      if (live.revision !== s.revision || (s.projectAt !== undefined && live.replacedAt !== s.projectAt) || !targetMatches(s)) return false;
      const ins = live.project.inserts.find(i => i.id === s.insertId); if (!ins) return false;
      const ops = styleOps(s, plain(ins)); if (!ops.length) return false;
      await be().applyOps(ops, { label: 'Vocal engineer: ' + s.preset.name, ifRevision: s.revision });
      return true;
    });
    await resync(); return applied;
  } catch { await resync(); return false; }
}
