// The voices this computer knows ("Fit to my voice"): what was measured of each, and which is in use.
// No sound is kept, only the numbers, and they stay on this computer.
import type { VoiceFit } from '../api/types';
import { createSignal } from '../lib/reactive';

export interface Voice extends VoiceFit { name: string }
interface Saved { list: Voice[]; use: string | null }
const KEY = 'wave.voices';
const load = (): Saved => { try { const v = JSON.parse(localStorage.getItem(KEY) ?? 'null'); return Array.isArray(v?.list) ? v : { list: [], use: null }; } catch { return { list: [], use: null }; } };
const [saved, set] = createSignal<Saved>(load());
const store = (v: Saved) => { set(v); try { localStorage.setItem(KEY, JSON.stringify(v)); } catch { /* private window */ } };

export const voices = () => saved().list;
/** The voice the vocal sounds are set for; null: as they come. */
export const voice = (): Voice | null => saved().list.find(v => v.name === saved().use) ?? null;
export const useVoice = (name: string | null) => store({ ...saved(), use: name });
export const saveVoice = (v: Voice) => store({ list: [...saved().list.filter(x => x.name !== v.name), v], use: v.name });
export const forgetVoice = (name: string) => store({ list: saved().list.filter(x => x.name !== name), use: saved().use === name ? null : saved().use });
