// The StinStudio suite effects (Forge, Expanse, Lens) on the UI side: "Restore original sound"
// for a device an older effect was upgraded to, and the face's helpers.
import type { AutoTarget, Catalog, Fx, FxKind, ParamDef, SuiteFace } from '../api/types';
import { takesKey } from './routing';

export const SUITE_KINDS: readonly FxKind[] = ['forge', 'expanse', 'lens', 'contour', 'grip', 'carve', 'crest', 'gyre', 'lyric', 'grove'];
export const isSuite = (type: FxKind) => SUITE_KINDS.includes(type);

/** dsp/suite/studio.rs `original_prefix`: where an upgraded effect's old parameter ids live in its suite device. */
export const ORIGINAL_PREFIX: Partial<Record<FxKind, string>> = {
  sat: 'sat.', multiband: 'mb.', patina: 'pat.', reverb: 'c.rev.', delay: 'c.dly.',
  pump: 'c.pump.', warp: 'c.warp.', half: 'c.half.', filter: 'c.flt.', comp: 'comp.', fet: 'fet.', gate: 'gate.', deess: 'deess.',
  eq: 'c.eq.', limit: 'c.lim.', master: 'c.mst.', chorus: 'c.cho.', phaser: 'c.pha.', stereo: 'c.st.',
  bloom: 'c.blm.', tune: 'ltune.', voice: 'lvoice.', rider: 'lrider.', denoise: 'ldenoise.', vocoder: 'lvocoder.',
};

/** dsp/suite/studio.rs `restore`: the effect `f` was upgraded from, in its place (same id, bypass,
 *  mix; the sidechain key where the old effect takes one). Null when there is none. */
export function restoredFx(f: Fx): Fx | null {
  if (!f.original) return null;
  const back: Fx = { ...structuredClone(f.original), id: f.id, bypass: f.bypass, mix: f.mix };
  delete back.key;
  if (f.key != null && takesKey(back.type)) back.key = f.key;
  if (back.mix === undefined) delete back.mix;
  return back;
}

/** dsp/suite/studio.rs `restore_automation`: lanes on the restored effect's prefixed rows move back to the old ids. */
export function restoreTargets(automations: { target: AutoTarget }[], fxId: number, kind: FxKind) {
  const prefix = ORIGINAL_PREFIX[kind];
  if (!prefix) return;
  for (const a of automations) {
    const tg = a.target;
    if (tg.kind === 'fx' && tg.fxId === fxId && tg.param.startsWith(prefix)) a.target = { ...tg, param: tg.param.slice(prefix.length) };
  }
}

/** The face of a suite effect from the catalog (null for another kind or an older engine). */
export const suiteFace = (cat: Catalog | null | undefined, type: FxKind): SuiteFace | null => cat?.suite?.[type] ?? null;

/** The current mode's eight big controls (row ids), the mode clamped to the faces there are. */
export function faceIds(face: SuiteFace, fx: Fx): string[] {
  const m = face.mode ? Math.round(fx.params[face.mode] ?? 0) : 0;
  // a mode whose face follows another row (Grip's Legacy: the old effect it runs)
  if (face.sub && m === face.sub.at) {
    const s = Math.round(fx.params[face.sub.row] ?? 0);
    return face.sub.faces[Math.min(Math.max(s, 0), face.sub.faces.length - 1)] ?? [];
  }
  return face.faces[Math.min(Math.max(m, 0), face.faces.length - 1)] ?? [];
}

/** Every row grouped as the table groups them: by the id's first part (`drive.b3.fb` is in
 *  `drive`), numbered blocks together (`lfo1.rate` and `lfo2.rate` in `lfo`, the matrix's
 *  `mod1`…`mod50` in `mod`); unprefixed rows form the group `''`. Groups keep the table's order. */
export function rowGroups(defs: ParamDef[]): { group: string; rows: ParamDef[] }[] {
  const out: { group: string; rows: ParamDef[] }[] = [];
  const at = new Map<string, number>();
  for (const d of defs) {
    const dot = d.id.indexOf('.'), g = dot < 0 ? '' : d.id.slice(0, dot).replace(/\d+$/, '');
    let i = at.get(g);
    if (i === undefined) { at.set(g, i = out.length); out.push({ group: g, rows: [] }); }
    out[i].rows.push(d);
  }
  return out;
}

/** Preset indices in browser order: the "Start here" set first (when `startHere`), or those
 *  carrying `tag`; all of them otherwise. */
export function presetPicks(face: SuiteFace, opts: { startHere?: boolean; tag?: string }): number[] {
  const ok = (i: number) => {
    const p = face.presets[i];
    if (!p) return false;
    if (opts.startHere) return p.startHere;
    if (opts.tag) return p.tags.includes(opts.tag);
    return true;
  };
  return face.presets.map((_, i) => i).filter(ok);
}

/** The tags the presets carry, in first-seen order, "Start here" left out (it has its own button). */
export function presetTags(face: SuiteFace): string[] {
  const seen = new Set<string>();
  for (const p of face.presets) for (const t of p.tags) if (t !== 'Start here') seen.add(t);
  return [...seen];
}

/** A group's name in "All controls": the table's short prefixes spelled out. */
export const GROUP_NAMES: Record<string, string> = {
  bass: 'Bass', drive: 'Drive', sq: 'Squash', wear: 'Wear', tape: 'Tape', fin: 'Finish', os: 'Oversampling', morph: 'Morph',
  space: 'Space', room: 'Room', echo: 'Echo', rev: 'Reverse', conv: 'Convolve', weq: 'Wet EQ', lfo: 'LFOs', env: 'Envelopes', fol: 'Followers',
  xy: 'XY pad', mod: 'Mod matrix', r: 'Mod matrix', sat: 'Classic Saturator', mb: 'Classic Multiband', pat: 'Classic Patina',
};

/** Group names that differ by device (Contour's `gate` is its Trance Gate, Grip's the old Gate). */
export const KIND_GROUP_NAMES: Partial<Record<FxKind, Record<string, string>>> = {
  contour: {
    volume: 'Volume lane', filter: 'Filter lane', pan: 'Pan lane', width: 'Width lane', pitch: 'Pitch lane', time: 'Time',
    drive: 'Drive lane', noise: 'Noise lane', crush: 'Crush lane', liquid: 'Liquid lane', pump: 'Pump', flt: 'Filter',
    gate: 'Trance Gate', det: 'Audio trigger', midi: 'MIDI trigger', xover: 'Bands', draw: 'Draw', squash: 'Squash', swing: 'Swing',
  },
  grip: {
    u: 'Upward', g: 'Gate', ds: 'De-ess', t: 'Transient', b: 'Bands',
    comp: 'Legacy Compressor', fet: 'Legacy FET', gate: 'Legacy Gate', deess: 'Legacy De-esser',
  },
  gyre: {
    chorus: 'Chorus', flange: 'Flange', phase: 'Phase', rot: 'Rotary', trem: 'Tremolo', shift: 'Shift', width: 'Width',
    rhythm: 'Rhythm', band: 'Bands', duck: 'Duck',
  },
  lyric: {
    tune: 'Tune', edit: 'Edit', voice: 'Voice', h1: 'Harmony 1', h2: 'Harmony 2', h3: 'Harmony 3', h4: 'Harmony 4', harm: 'Harmony',
    level: 'Level', clean: 'Clean', talk: 'Talk', throw: 'Throw', ltune: 'Legacy Pitch Correct', lvoice: 'Legacy Voice',
    lrider: 'Legacy Leveler', ldenoise: 'Legacy Denoiser', lvocoder: 'Legacy Vocoder',
  },
};

/** A group's name in "All controls" for device `kind` (null: the group has no name of its own). */
export const groupName = (kind: FxKind, g: string): string | null => KIND_GROUP_NAMES[kind]?.[g] ?? GROUP_NAMES[g] ?? null;

/** Lyric's Legacy mode (lyric/params.rs `MODE_LEGACY`). */
const LYRIC_LEGACY = 6;

/** A Pitch Correct, or a Lyric playing the old one in Legacy (how an older project's opens):
 *  dsp/suite/studio.rs `lyric_legacy_kind`. */
export const isModernPitchCorrect = (f: Fx): boolean => f.type === 'lyric' && Math.round(f.params.mode ?? 0) === 0;
export const isPitchCorrect = (f: Fx): boolean =>
  f.type === 'tune' || isModernPitchCorrect(f) || (f.type === 'lyric' && Math.round(f.params.mode ?? 0) === LYRIC_LEGACY && Math.round(f.params.legacy ?? 0) === 0);

/** Explicit key selection, correctly encoded for each live correction processor. */
export function detectedPitchKeyParams(f: Fx, key: number, scale: number): Record<string, number> {
  const p = { ...f.params };
  if (isModernPitchCorrect(f)) {
    p['tune.key'] = key + 1; p['tune.scale'] = scale + 1;
  } else if (f.type === 'lyric') {
    p['ltune.key'] = key; p['ltune.scale'] = scale;
  } else {
    p.key = key; p.scale = scale;
  }
  return p;
}

/** A Pitch Correct's parameters on its own ids (a Lyric in Legacy keeps them under `ltune.`). */
export function pitchCorrectParams(f: Fx): Record<string, number> {
  if (f.type !== 'lyric') return f.params;
  if (isModernPitchCorrect(f)) {
    // Zero in either selector means follow the song, rather than a chosen C/chromatic.
    const k = Math.round(f.params['tune.key'] ?? 0);
    const sc = Math.round(f.params['tune.scale'] ?? 0);
    return { key: Math.max(0, k - 1), scale: k > 0 && sc > 0 ? sc - 1 : 0 };
  }
  const out: Record<string, number> = {};
  for (const [k, v] of Object.entries(f.params)) if (k.startsWith('ltune.')) out[k.slice(6)] = v;
  return out;
}
