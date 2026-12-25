// FL Studio's quick mute: double right-click and hold, then sweep. FL turns on the Mute tool
// for as long as the second press is held. A single right-click still deletes what is under
// it, so FL users start the gesture on empty space. StinStudio keeps every right-click and
// right-drag a delete, and starts the mute sweep only when the second press follows a clean
// right-click on empty space: nothing deleted, no drag, the same spot, within the double-click
// time. A right press on a note or clip always deletes, and two quick delete strokes in a row
// stay two delete strokes.
import { DBL_SLOP } from '../ui/drag';

/** Time from releasing the first right-click to the second press (ms): dblCheck's window. */
export const MUTE_ARM_MS = 320;

let arm: { scope: string; t: number; x: number; y: number } | null = null;

/** A right-click on empty space ended without deleting or dragging: a second press at (x, y)
 * soon after starts a mute sweep. `scope` keeps views apart (the Playlist, the Piano roll). */
export function armMuteSweep(scope: string, x: number, y: number) {
  arm = { scope, t: performance.now(), x, y };
}

/** Every right press calls this once: true when it is the second press of the double
 * right-click (then it sweeps mute). It always disarms, so a third press deletes again. */
export function takeMuteSweep(scope: string, x: number, y: number): boolean {
  const a = arm;
  arm = null;
  return !!a && a.scope === scope && performance.now() - a.t < MUTE_ARM_MS && Math.hypot(x - a.x, y - a.y) <= DBL_SLOP;
}

/** Test hook: forget the armed click. */
export function resetMuteArm() { arm = null; }
