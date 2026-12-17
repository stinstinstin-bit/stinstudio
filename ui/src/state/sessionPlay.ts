// What the Session view plays, from telemetry. Kept apart from session.ts so the telemetry module
// (imported by node-environment tests) doesn't pull in the store and the UI state.
import type { SessionTrackF } from '../api/telemetry';
import { createSignal } from '../lib/reactive';

// Telemetry sends only the tracks that are not idle.

const [busy, setBusy] = createSignal<readonly SessionTrackF[]>([]);
/** Takes a telemetry frame's Session tracks in; the frame builds a new array only when they changed. */
export function noteSession(list: readonly SessionTrackF[]) { if (list !== busy()) setBusy(list); }
/** Track `track`'s state: the playing slot's clip (−1 = none), queued, follows the arrangement. */
export function trackState(track: number): SessionTrackF {
  return busy().find(x => x.track === track) ?? { track, clip: -1, queued: false, follows: true };
}
/** Any track no longer follows the arrangement (Back to Arrangement lights; its lanes are dimmed). */
export const anyOverridden = () => busy().some(x => !x.follows);
export const overridden = (track: number) => !trackState(track).follows;
