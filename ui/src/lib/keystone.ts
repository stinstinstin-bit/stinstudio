// Keystone in front of a channel's instrument (`project.stin.keystone`, by channel id; the engine
// side is crates/engine/src/dsp/suite/kstudio.rs): its genre styles and parts. A style's values are
// built by the engine (op `keystoneStyle`, in the song's key); "Use as notes" prints it into a new
// pattern (op `keystoneNotes`).
import type { Channel, KeystoneCatalog, KeystoneState, Op, Project } from '../api/types';

export const keystoneCatalog = (cat: { keystone?: KeystoneCatalog } | null | undefined) => cat?.keystone ?? null;

export const keystoneOf = (p: Pick<Project, 'stin'>, chanId: number): KeystoneState | null => p.stin?.keystone?.[String(chanId)] ?? null;

/** Channels whose Keystone plays live (kstudio.rs `runs_live`): Synth channels (not Hybrid) and
 *  plugin instruments; Pulse and Chop channels too. */
export const keystoneLive = (c: Channel) => !c.frozen && (c.kind === 'synth' || c.kind === 'plugin');

/** The op that sets style `style`'s part `part` (0 bass, 1 chords, 2 arp, 3 hook) with `seed`. */
export const keystoneStyleOp = (chanId: number, style: number, part: number, seed = 0): Op => ({ op: 'keystoneStyle', chanId, style, part, seed });

/** Keystone off the channel. */
export const keystoneOffOp = (chanId: number): Op => ({ op: 'keystoneStyle', chanId });

/** Styles grouped by family for the browser, in catalog order. */
export function keystoneFamilies(cat: KeystoneCatalog): { family: string; styles: { i: number; name: string; bpm: number }[] }[] {
  const out: { family: string; styles: { i: number; name: string; bpm: number }[] }[] = [];
  cat.styles.forEach((s, i) => {
    let g = out.find(x => x.family === s.family);
    if (!g) out.push(g = { family: s.family, styles: [] });
    g.styles.push({ i, name: s.name, bpm: s.bpm });
  });
  return out;
}
