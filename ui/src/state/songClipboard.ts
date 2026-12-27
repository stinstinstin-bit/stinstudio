// Copy and paste between two running copies of the app: a copy also goes on the system clipboard,
// and when a window gets the focus (the user comes from the other copy) what the other one copied
// is taken over, so Ctrl+V pastes it. Inside one copy the clipboards work as they always did.
import { be } from '../api/backend';
import { packSongClip, parseSongClip, type SongClip } from '../lib/songClip';

/** The clip this copy wrote or took last: the clipboard still holding it brings nothing new. */
let seen = '';
let reading: Promise<void> | null = null;
/** Taken over before the panel it is for was loaded. */
let waiting: SongClip | null = null;
const takers = new Map<SongClip['kind'], (c: SongClip) => void>();

/** Puts what was just copied on the system clipboard (not possible, as in the browser: it stays inside this copy). */
export function shareClip(clip: SongClip | null) {
  waiting = null;
  const id = Math.random().toString(36).slice(2) + Date.now().toString(36);
  seen = id; // also stops a look under way from replacing what was just copied
  if (clip) void (async () => be().songClipWrite(packSongClip(id, clip)))().catch(e => console.warn('[wave] clipboard:', e));
}

/** `fn` gets every clip of this kind another copy hands over. */
export function takeClips<K extends SongClip['kind']>(kind: K, fn: (c: Extract<SongClip, { kind: K }>) => void) {
  takers.set(kind, fn as (c: SongClip) => void);
  if (waiting?.kind === kind) { const c = waiting; waiting = null; takers.get(kind)!(c); }
}

/** Looks at the system clipboard; something another copy put there becomes this copy's clipboard. */
export function lookForClip(): Promise<void> {
  if (reading) return reading;
  const before = seen;
  reading = (async () => {
    try {
      const got = parseSongClip(await be().songClipRead());
      if (!got || got.id === seen || seen !== before) return; // nothing, ours, or something was copied here meanwhile
      seen = got.id;
      const take = takers.get(got.clip.kind);
      if (take) take(got.clip); else waiting = got.clip;
    } catch { /* no clipboard: pasting works inside this copy */ }
  })();
  void reading.finally(() => { reading = null; });
  return reading;
}

/** Runs a paste: at once, or when the look that a focus started has finished. */
export function whenLooked(paste: () => void) { if (reading) void reading.then(paste); else paste(); }
