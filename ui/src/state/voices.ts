// The voices this computer knows ("Fit to my voice"): what was measured of each, and which is in use.
// No sound is kept, only the numbers, and they stay on this computer.
import type { AudioStatus, VoiceFit } from '../api/types';
import { audioStatus } from './audioWatch';
import { createSignal } from '../lib/reactive';

export interface Voice extends VoiceFit { name: string; fittedAt?: string }
interface Saved { list: Voice[]; use: string | null }
const KEY = 'wave.voices';
const load = (): Saved => { try { const v = JSON.parse(localStorage.getItem(KEY) ?? 'null'); return Array.isArray(v?.list) ? v : { list: [], use: null }; } catch { return { list: [], use: null }; } };
const [saved, set] = createSignal<Saved>(load());
const store = (v: Saved) => { set(v); try { localStorage.setItem(KEY, JSON.stringify(v)); } catch { /* private window */ } };

export const voices = () => saved().list;
/** Selected user profile, including one temporarily inactive on a different mic. */
export const voice = (): Voice | null => saved().list.find(v => v.name === saved().use) ?? null;
export type SetupCompatibility = 'match' | 'unknown' | 'mismatch';
export function setupCompatibility(v: Voice, status: AudioStatus | null): SetupCompatibility {
  const m=v.setup;
  if (!m || !status) return 'unknown';
  if (status.host!==m.host || (status.actualHost && status.actualHost!==m.actualHost) || (status.inputChannel??0)!==m.inputChannel ||
      (status.actualInput && status.actualInput!==m.actualInput) || (status.actualInputRate!=null && status.actualInputRate!==m.inputRate) ||
      (status.input!=null && status.input!==m.actualInput && status.input!==m.selectedInput)) return 'mismatch';
  if (status.inputError) return 'unknown';
  // A pinned name can be compared without opening the microphone. A dormant system-default
  // input cannot be identified merely from the fact that its selector is "Auto".
  return status.actualInput===m.actualInput || (status.input!=null && status.input===m.actualInput) ? 'match' : 'unknown';
}
const setupKey=(s:AudioStatus|null)=>JSON.stringify([s?.host??null,s?.actualHost??null,s?.input??null,s?.inputChannel??0,s?.actualInput??null,s?.actualInputRate??null,s?.inputError??null]);
const [manual,setManual]=createSignal<{name:string;key:string}|null>(null);
/** Only use a compatible fit for automatic defaults; explicit use on this setup is session-only.
 * Never rewrite an already-created track when a device changes. */
export const voiceForSetup=():Voice|null=>{
  const v=voice(),s=audioStatus(),m=manual();
  return v && (setupCompatibility(v,s)==='match' || (m?.name===v.name && m.key===setupKey(s))) ? v : null;
};
export const useVoice = (name: string | null) => { setManual(name?{name,key:setupKey(audioStatus())}:null); store({ ...saved(), use: name }); };
export const saveVoice = (v: Voice) => { setManual(setupCompatibility(v,audioStatus())==='mismatch'?null:{name:v.name,key:setupKey(audioStatus())}); store({ list: [...saved().list.filter(x => x.name !== v.name), v], use: v.name }); };
export const forgetVoice = (name: string) => { if(manual()?.name===name)setManual(null);store({ list: saved().list.filter(x => x.name !== name), use: saved().use === name ? null : saved().use }); };
