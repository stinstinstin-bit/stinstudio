// One DAW-wide assistant session: pressing the toolbar button or the bound key
// never arms or creates a vocal track, and never starts recording by itself.
import { createSignal } from '../lib/reactive';
import { replacedAtOf } from './edit';
export const [studioAssistantOpen, setStudioAssistantOpen] = createSignal(false);
export const [assistantInitialQuery, setAssistantInitialQuery] = createSignal('');
export function openStudioAssistant(query?: string) { if(query!==undefined || !studioAssistantOpen())setAssistantInitialQuery(query??''); setStudioAssistantOpen(true); }
export function closeStudioAssistant() { setStudioAssistantOpen(false); setAssistantInitialQuery(''); }

type Turn = { question:string; answer:string };
const [history,setHistory]=createSignal<Turn[]>([]);let historyProject:number|undefined;
export function assistantHistory():Turn[]{return historyProject===replacedAtOf()?history():[];}
export function rememberAssistant(question:string,answer:string){const at=replacedAtOf();if(at!==historyProject){historyProject=at;setHistory([]);}setHistory(xs=>[...xs,{question:question.slice(0,1200),answer:answer.slice(0,2000)}].slice(-6));}
export function clearAssistantConversation(){historyProject=replacedAtOf();setHistory([]);}
