// Edit → Match the new colors: an older song's tracks, parts and mixer in the look's own color family. One undo step;
// nothing but colors changes, and only when it is asked for.
import type { Op } from '../api/types';
import { lookColor } from '../lib/color';
import { t } from '../lib/i18n';
import type { Project } from '../api/types';
import { commit } from './edit';
import { plain, rawOf, S } from './store';
import { say } from './ui';

/** The ops that recolor song `p`; empty when it has only the look's colors. */
export function matchColorOps(p: Project): Op[] {
  const ops: Op[] = [], differs = (c: string) => lookColor(c) !== c;
  for (const x of p.inserts) if (differs(x.color)) ops.push({ op: 'putInsert', insert: { ...plain(x), color: lookColor(x.color) } });
  for (const x of p.channels ?? []) if (differs(x.color)) ops.push({ op: 'putChannel', channel: { ...plain(x), color: lookColor(x.color) } } as Op);
  for (const x of p.tracks) if (differs(x.color)) ops.push({ op: 'putTrack', track: { ...plain(x), color: lookColor(x.color) } });
  for (const x of p.patterns) if (differs(x.color)) ops.push({ op: 'putPattern', pattern: { ...plain(x), color: lookColor(x.color) } });
  for (const x of p.sources) if (differs(x.color)) ops.push({ op: 'putSource', source: { ...plain(x), color: lookColor(x.color) } });
  for (const x of p.automations ?? []) if (differs(x.color)) ops.push({ op: 'putAutomation', automation: { ...plain(x), color: lookColor(x.color) } });
  return ops;
}

export function matchColors() {
  const ops = matchColorOps(rawOf(S.project));
  if (!ops.length) return say(t('a.mn.matchColorsNone'));
  void commit(ops, t('a.mn.matchColors'));
  say(t('a.mn.matchColorsDone'));
}
