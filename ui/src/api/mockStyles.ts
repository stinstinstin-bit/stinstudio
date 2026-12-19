// The browser mock's Styles (engine `styles::api`): the Start here list by name, your Styles kept
// in memory, role guesses from channel names, and edits that land as ops so undo and the mixer
// header's Style macros behave as in the app. The mock has no instruments: a Restyle or a New song
// in Style changes the tempo, key and Style link only.
import type { Op, Project, StyleLink } from './types';

export interface MockStyle {
  name: string;
  summary: string;
  tags: string[];
  draft?: boolean;
  roles: string[];
  macros: string[];
  bpm: number;
  key: number;
}

const MACROS = ['Grit', 'Swing', 'Space', 'Darkness', 'Bounce', 'Width', 'Age', 'Energy'];

const fac = (name: string, bpm: number, key: number, tags: string[], lead = true): MockStyle => {
  const roles = ['drums', 'bass', 'chords', ...(lead ? ['lead'] : []), 'master'];
  return { name, bpm, key, tags: ['Start here', ...tags], roles, macros: MACROS, summary: `${roles.map(r => r[0].toUpperCase() + r.slice(1)).join(', ')} · ${bpm} BPM` };
};

/** styles/factory.rs, by name, tempo and key. */
export const MOCK_START_HERE: MockStyle[] = [
  fac('Rolling Tech House 126', 126, 9, ['tech house', 'club']),
  fac('Swung Minimal 130', 130, 2, ['minimal', 'rominimal']),
  fac('Two-Step Garage 132', 132, 5, ['ukg', 'garage', '2-step']),
  fac('Speed Garage Organ', 134, 7, ['speed garage', 'garage'], false),
  fac('Bassline Pressure', 138, 4, ['bassline', 'niche'], false),
  fac('Bass House Growl', 126, 7, ['bass house'], false),
  fac('Afro Latin Tech 124', 124, 9, ['afro', 'latin', 'tech house']),
  fac('Amapiano Log 113', 113, 5, ['amapiano'], false),
  fac('Acid Warehouse 132', 132, 9, ['acid', 'techno'], false),
  fac('Melodic Wash 122', 122, 2, ['melodic house']),
  fac('Riddim Weight 140', 140, 5, ['riddim', 'dubstep']),
  fac('Jungle Roller 174', 174, 9, ['jungle', 'drum and bass'], false),
  fac('Hard Rumble 155', 155, 5, ['hard techno']),
  fac('Trance Gate 138', 138, 9, ['trance']),
  fac('Jersey Bounce 140', 140, 2, ['jersey club'], false),
];

/** capture.rs `guess_role`, by channel name (the mock has no Keystone or instruments to read). */
export function guessRole(name: string): string {
  const n = name.toLowerCase(), has = (w: string[]) => w.some(x => n.includes(x));
  if (has(['kick'])) return 'kick';
  if (has(['bass', 'sub', '808', 'reese', 'wob'])) return 'bass';
  if (has(['vox', 'vocal', 'voice', 'acap', 'chop'])) return 'vocal';
  if (has(['chord', 'pad', 'keys', 'piano', 'organ', 'stab', 'rhodes', 'string'])) return 'chords';
  if (has(['lead', 'pluck', 'arp', 'hook', 'melody', 'bell'])) return 'lead';
  if (has(['fx', 'riser', 'sweep', 'impact', 'noise', 'crash'])) return 'fx';
  return 'drums';
}

export function mockRoles(p: Project) {
  return [
    ...(p.channels ?? []).map(c => ({ chan: c.id, role: guessRole(c.name), name: c.name, include: true })),
    { insert: 0, role: 'master', name: 'Master', include: true },
  ];
}

/** apply.rs `propose_mapping`: each part onto the first channel of its role not yet taken. */
export function mockMapping(p: Project, s: MockStyle) {
  const rows = mockRoles(p), taken = new Set<string>();
  return s.roles.map(role => {
    const r = rows.find(x => (x.role === role || (role === 'kick' && x.role === 'drums')) && !taken.has(JSON.stringify(x)) && ('chan' in x) === (role !== 'master' && role !== 'bus'));
    if (!r) return { part: role };
    taken.add(JSON.stringify(r));
    return 'chan' in r ? { part: role, chan: r.chan } : { part: role, insert: r.insert };
  });
}

/** The Style link a mock apply leaves: the 8 macros, each moving the first insert's width. */
export function mockLink(s: MockStyle, p: Project): StyleLink {
  const ins = p.inserts.find(i => i.id !== 0)?.id ?? 0;
  return { name: s.name, macros: s.macros.map(name => ({ name, value: 0.5, targets: [{ kind: 'insertWidth', insert: ins, min: 0.6, max: 1.4 }] })) };
}

/** The ops of a mock Restyle or New song in Style. */
export function mockApplyOps(p: Project, s: MockStyle, song: boolean): Op[] {
  const ops: Op[] = [];
  if (song) {
    if (p.bpm !== s.bpm) ops.push({ op: 'setBpm', bpm: s.bpm });
    ops.push({ op: 'setKey', key: s.key, scale: 2 });
  }
  ops.push({ op: 'setStyleLink', link: mockLink(s, p) });
  return ops;
}

/** apply.rs `macro_ops` on the mock's one target kind (insert width) and the macro's value. */
export function mockMacroOps(p: Project, index: number, value: number): Op[] {
  const link = p.stin?.style;
  const m = link?.macros?.[index];
  if (!link || !m) throw new Error(`the Style has no macro ${index}`);
  const v = Math.min(1, Math.max(0, value));
  const ops: Op[] = [];
  for (const tg of m.targets) {
    if (tg.kind !== 'insertWidth') continue;
    const ins = p.inserts.find(i => i.id === tg.insert);
    if (ins) ops.push({ op: 'putInsert', insert: { ...ins, width: tg.min + (tg.max - tg.min) * v } });
  }
  const macros = link.macros!.map((x, i) => i === index ? { ...x, value: v } : x);
  ops.push({ op: 'setStyleLink', link: { ...link, macros } });
  return ops;
}

/** blend.rs `slots`: the choices of a blend, on their default side or the one given. */
export function mockSlots(a: MockStyle, b: MockStyle, t: number, sides: Record<string, 'A' | 'B'>) {
  const side = (id: string) => sides[id] ?? (t < 0.5 ? 'A' : 'B');
  const ids: [string, string][] = [
    ...[...new Set([...a.roles, ...b.roles])].filter(r => r !== 'master').map(r => [`${r}.instrument`, `${r}: instrument`] as [string, string]),
    ['groove', 'groove template'], ['song', 'feel and Blueprint'], ['theory', 'scale'], ['macros', 'Style macros'],
  ];
  return ids.map(([id, label]) => ({ id, label, a: a.name, b: b.name, side: side(id) }));
}
