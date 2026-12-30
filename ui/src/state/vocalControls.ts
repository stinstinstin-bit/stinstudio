// The same direct controls in the Vocal Window, accessible through typed or
// intentionally transcribed commands. No preset replacement; one edit only.
import type { Fx, Id } from '../api/types';
import { be } from '../api/backend';
import { enqueue, projectRevision, replacedAtOf, resync } from './edit';
import { plain, S } from './store';
import { asLyricTune, fxOf, sectionMatchesForCommand, setKeepTune, TUNES, withAmount, type Section } from './vocalChain';
import { vocalTarget } from './vocalRec';

type Target = 'tune'|'space'|'echo'|'double';
export type VocalControl = { section: Section; on: boolean } | { section: Target; percent: number } | { section: "tune"; style: string };
const names: Record<string,Section> = { 'autotune':'tune','auto tune':'tune','pitch correction':'tune','tuning':'tune','tune':'tune',
  'reverb':'space','room':'space','delay':'echo','echo':'echo','doubling':'double','doubles':'double','chorus':'double',
  'de esser':'clean','de esser amount':'clean','deesser':'clean','compression':'punch','compressor':'punch','saturation':'dirt','grit':'dirt','limiter':'limit' };
const phrase = Object.keys(names).sort((a,b)=>b.length-a.length).join('|');
const label = (s:Section) => ({ tune:'Pitch correction',space:'Reverb',echo:'Echo',double:'Doubles',clean:'De-esser',punch:'Compressor',dirt:'Saturation',clarity:'EQ',limit:'Limiter' })[s];
export function parseVocalControl(query:string):VocalControl|null {
  const q=query.toLowerCase().replace(/[’']/g,'').replace(/[^a-z0-9.%]+/g,' ').trim()
    .replace(/^(?:hey stinstudio |can you |could you |please )+/,'').replace(/\s+please$/,'');
  const style = q.match(/^(?:set|switch|change) (?:my |the )?(?:autotune|auto tune|pitch correction|tuning) (?:style )?(?:to )?(natural|classic|normal|smooth|melodic|hard|hard tune|robot|robotic|robot vocoder|high pitch|deep pitch|low pitch)$/);
  if (style) { const name=style[1]; return { section:'tune', style: ({ normal:'classic', 'hard tune':'hard', robotic:'robot', 'robot vocoder':'robot', 'high pitch':'high-pitch', 'deep pitch':'deep-pitch', 'low pitch':'deep-pitch' } as Record<string,string>)[name] ?? name }; }
  const toggle = q.match(new RegExp('^(?:turn|switch|enable|disable) (?:(on|off) )?(?:the |my )?('+phrase+')(?: (on|off))?$'));
  if(toggle) {
    const section=names[toggle[2]]!;
    const choice=toggle[1]??toggle[3]??(q.startsWith('enable')?'on':q.startsWith('disable')?'off':null);
    if(choice) return {section,on:choice==='on'};
  }
  const amount = q.match(new RegExp('^(?:(?:set|change|adjust|make) )?(?:the |my )?('+phrase+')(?: (?:amount|strength|mix|wetness))?(?: to| at)? (\\d{1,3}(?:\\.\\d+)?)\\s*(?:%|per ?cent)$'));
  if(!amount) return null;
  const section=names[amount[1]]!, percent=Number(amount[2]);
  if(!['tune','space','echo','double'].includes(section)) return null;
  if(!Number.isFinite(percent)||percent<0||percent>100) throw Error('Choose an amount between 0 and 100 percent.');
  return {section:section as Target,percent};
}
export interface VocalControlSuggestion {
  trackId:Id; insertId:Id; trackName:string; fxId:Id; revision:number; projectAt:number|undefined;
  section:Section; description:string; after:Fx;
}
function targetMatches(p:VocalControlSuggestion):boolean {
  const v=vocalTarget(S.project), track=S.project.tracks.findIndex(t=>t.id===p.trackId);
  return !!v&&track>=0&&v.track.id===p.trackId&&v.insert.id===p.insertId&&
    S.project.tracks.filter(t=>t.insert===p.insertId).length===1&&!S.project.channels?.some(c=>c.insert===p.insertId)&&
    !S.project.clips.some(c=>c.track!==track&&c.insert===p.insertId)&&
    v.insert.fx.filter(f=>sectionMatchesForCommand(f,p.section)).length===1&&fxOf(v.insert,p.section)?.id===p.fxId&&
    projectRevision()===p.revision&&replacedAtOf()===p.projectAt;
}
export function suggestVocalControl(c:VocalControl):VocalControlSuggestion {
  const v=vocalTarget(S.project);
  if(!v) throw Error('Select a vocal track first.');
  const f=fxOf(v.insert,c.section);
  if(!f) throw Error(label(c.section)+' is not present. Choose a vocal preset or add it first.');
  const before=plain(f);
  const style='style' in c?TUNES.find(x=>x.id===c.style):undefined;
  if ('style' in c && !style) throw Error('Choose a known AutoTune character.');
  const base='style' in c?asLyricTune(before):before;
  const after='style' in c?{...base,bypass:false,params:{...base.params,...style!.set}}:'on' in c?{...before,bypass:!c.on}:c.section==='tune'?withAmount('tune',before,c.percent/100):
    {...before,params:{...before.params,mix:c.percent}};
  const description=label(c.section)+': '+('style' in c?c.style:'on' in c?(c.on?'on':'off'):c.percent+'%');
  const p={trackId:v.track.id,insertId:v.insert.id,trackName:v.track.name,fxId:f.id,revision:projectRevision(),projectAt:replacedAtOf(),
    section:c.section,description,after};
  if(!targetMatches(p)) throw Error('Select a vocal with its own unique effect and mixer insert.');
  if(JSON.stringify(after)===JSON.stringify(before)) throw Error(description+' already set.');
  return p;
}
export async function applyVocalControl(p:VocalControlSuggestion):Promise<boolean> {
  try {
    const applied=await enqueue(async()=>{
      if(!targetMatches(p))return false;
      const live=await be().getState();
      if(live.revision!==p.revision||(p.projectAt!==undefined&&live.replacedAt!==p.projectAt)||!targetMatches(p))return false;
      const insert=live.project.inserts.find(i=>i.id===p.insertId);
      if(!insert||!insert.fx.some(f=>f.id===p.fxId))return false;
      await be().applyOps([{op:'putFx',insertId:p.insertId,fx:p.after}],{label:'Vocal engineer: '+p.description,ifRevision:p.revision});
      return true;
    });
    if (applied && p.section==='tune') setKeepTune(true);
    await resync();return applied;
  }catch{await resync();return false;}
}
