import { createSignal } from '../lib/reactive';
import { pttChord, pttChordReleased } from '../lib/pttBinding';
import { typingIn } from '../lib/keys';
import { typingOn } from './typingKeys';
import { prefs, setPref } from './prefs';
import { S } from './store';
import { U } from './ui';
import { openStudioAssistant, studioAssistantOpen } from './studioAssistant';
import { modalOpen } from '../ui/modal';

const [bindState,setBindState] = createSignal<'idle'|'armed'|'invalid'>('idle');
const [pttLease,setPttLease] = createSignal({held:false,cancelled:false,generation:0});
export { bindState, pttLease };
let activeChord = '';
export const pttTransportBlocked = () => !!(S.transport.playing || S.transport.rec || S.transport.monitor || U.playing || U.patPlaying || U.previewing);
export function armPttBinding() { cancelPttBinding(); setBindState('armed'); }
export function cancelPttBinding() { setBindState('idle'); }
export function clearPttBinding() { cancelPttBinding(); cancelPtt(); setPref('pttBinding',''); }
function take(e:KeyboardEvent) { e.preventDefault(); e.stopImmediatePropagation(); }
export function pttKeyDown(e:KeyboardEvent) {
  if (bindState()!=='idle') {
    take(e);
    if (e.key==='Escape') { cancelPttBinding(); return; }
    if (e.repeat || ['Control','Meta','Alt','Shift'].includes(e.key)) return;
    const key=pttChord(e);
    if (!key) { setBindState('invalid'); return; }
    setPref('pttBinding',key); cancelPttBinding(); return;
  }
  const chord=prefs().pttBinding;
  if (!chord || pttChord(e)!==chord) return;
  if (activeChord===chord) { take(e); return; } // never reopen on repeat
  const bare = !chord.includes('+');
  if ((bare && (typingIn(e.target as HTMLElement)||typingOn())) || (modalOpen()&&!studioAssistantOpen()) || U.openingProject || e.repeat || pttTransportBlocked()) return;
  take(e);
  activeChord=chord; setPttLease({held:true,cancelled:false,generation:pttLease().generation+1});
  if (!studioAssistantOpen()) openStudioAssistant();
}
export function pttKeyUp(e:KeyboardEvent) {
  if (!activeChord||!pttChordReleased(activeChord,e)) return;
  const code=activeChord.split('+').at(-1);
  if (e.code===code) take(e);
  // Let an ordinary modifier release reach the rest of the app, e.g. its Alt hint.
  activeChord=''; setPttLease({...pttLease(),held:false,cancelled:false});
}
export function cancelPtt() {
  if (!activeChord&&!pttLease().held) return;
  activeChord=''; setPttLease({...pttLease(),held:false,cancelled:true});
}
export function pttBlur() { cancelPttBinding(); cancelPtt(); }
