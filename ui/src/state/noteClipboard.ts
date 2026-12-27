// The note clipboard the Piano roll pastes from (Ctrl+V), shared across patterns. The Piano roll
// copies notes into it; the pitch editor copies a vocal's notes into it ("Copy notes"). Another
// running copy of the app hands its notes over through songClipboard.
import type { Note } from '../api/types';
import type { ChannelClip } from '../lib/pattern';
import { shareClip, takeClips } from './songClipboard';

export const noteClip: {
  notes: Note[];
  /** Step the copied block is measured from (absent: its first note), so a paste keeps the notes' place in the bar. */
  from: number | null;
  /** Where the next paste lands (absent: right after the copied block in the pattern it came from). */
  at: number | null;
} = { notes: [], from: null, at: null };

function hold(notes: Note[], from: number | null, at: number | null) {
  noteClip.notes = notes; noteClip.from = from; noteClip.at = at;
}
export function setNoteClip(notes: Note[], from: number | null = null, at: number | null = null) {
  hold(notes, from, at);
  shareClip({ kind: 'roll', notes, from, at });
}
takeClips('roll', c => hold(c.notes, c.from, c.at));

/** The Channel Rack's clipboard (Ctrl+C / X / V): one channel's notes, kept apart from the Piano roll's and the playlist's. */
export const rackClip: { notes: ChannelClip | null } = { notes: null };
export function setRackClip(notes: ChannelClip) {
  rackClip.notes = notes;
  shareClip({ kind: 'rack', notes: notes.map(n => ({ ...n, ch: 0 })), from: null, at: null });
}
takeClips('rack', c => { rackClip.notes = c.notes.map(({ ch: _ch, ...n }) => n); });
