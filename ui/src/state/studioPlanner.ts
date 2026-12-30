// The engineer reasons over the live DAW catalog, rather than a vocal-only list.
// All generated changes are resolved to real app actions or revision-checked
// engine operations. No shell, external API, recording, or edit on mere query.
import { be } from '../api/backend';
import type { AnyBuiltinKind, Channel, Note, Op, Pattern, Track, Project } from '../api/types';
import { FAMILY } from '../lib/color';
import { newTrack } from '../lib/clipOps';
import { TOUR_CHAPTERS } from '../lib/featureTour';
import { octaveReturnPlan, OCTAVE_RETURN } from '../lib/octaveReturn';
import { routeNewChannels } from '../lib/mixer';
import { newFx } from '../lib/presets';
import { shortcuts } from '../lib/shortcutList';
import { newSynthChannel } from '../lib/synth';
import { scaleMask } from '../lib/pitch';
import { findClashes } from './clashes';
import { showMixer } from './mixView';
import * as A from './actions';
import { enqueue, projectRevision, replacedAtOf, resync } from './edit';
import { openNebula, setNebQuery } from './nebula';
import { setCurPattern, selectChannel } from './pattern';
import { setKeyOp, songKey } from './songKey';
import { allocId, plain, rawOf, S, setTransport } from './store';
import { U, setU } from './ui';
import { SECTIONS, sectionFx, VOCAL_PRESETS, type VocalPreset } from './vocalChain';
import { styleForQuery } from './vocalAssistant';
import type { Cmd } from '../views/Palette';
import { assistantHistory } from './studioAssistant';
import { chainOf, pickVocal, prepareVocalTransport, type VocalSound } from './vocalRec';
import { eqOf } from '../lib/stripEq';

export type EngineerPlan = { answer: string; actions?: string[]; run?: () => Promise<string> };
let schemaOps: Record<string,unknown>={};
const normal = (s:string) => s.toLowerCase().replace(/[^a-z0-9#]+/g,' ').trim();
const noteNames = ['C','C#','D','D#','E','F','F#','G','G#','A','A#','B'];
const scales: Record<string,number> = {'major':1,'natural minor':2,'minor':2,'major pentatonic':3,'minor pentatonic':4,'harmonic minor':5,'blues':6,'dorian':7,'phrygian':8,'phrygian dominant':9,'lydian':10,'mixolydian':11,'chromatic':0};
const scaleName=(scale:number)=>Object.keys(scales).find(s=>scales[s]===scale)??'chromatic';
const words = (s:string) => normal(s).split(/\s+/).filter(w => w.length>2&&!['the','and','can','how','what','does','with','you','for','make','give','show','please','want','this','from','about','use','need','could','would','your','our'].includes(w));
const overlap = (a:string,b:string) => { const hay = normal(b); return [...new Set(words(a))].filter(w=>hay.includes(w)).length; };
function fail(message:string):never {throw Error(message);}
const cleanName = (s:string) => s.trim().replace(/[^\w .–-]/g,'').slice(0,72) || 'Studio sound';
function enginePlan(label: string, details: string, build:()=>{ops:Op[]; after?:()=>void; finish?:()=>Promise<string>}):EngineerPlan {
  const rev=projectRevision(), projectAt=replacedAtOf();
  return {answer: details, actions:[label],run:async()=>{
    if (projectAt!==replacedAtOf()||rev!==projectRevision()) fail('The project changed. Plan again.');
    const result=build();
    const accepted=await enqueue(async()=>{
      const live=await be().getState();
      if(live.revision!==rev||(projectAt!==undefined&&live.replacedAt!==projectAt)) return false;
      if(result.ops.length) await be().applyOps(result.ops,{label:'Studio engineer: '+label,ifRevision:rev});
      return true;
    });
    await resync(); if(!accepted) fail('The project changed before the edit. Plan again.');
    result.after?.(); return result.finish ? await result.finish() : label+' applied. Undo is available.';
  }};
}
function readKey(q:string):{root:number;scale:number}|null {
  const m=q.match(/\b([a-g])\s*(#|b|sharp|flat)?\s*(harmonic minor|natural minor|major pentatonic|minor pentatonic|phrygian dominant|major|minor|blues|dorian|phrygian|lydian|mixolydian|chromatic)\b/i); if(!m)return null;
  const base=noteNames.indexOf(m[1].toUpperCase()); if(base<0)return null;
  const sign=m[2]?.toLowerCase(); return {root:(base+(sign==='#'||sign==='sharp'?1:sign==='b'||sign==='flat'?-1:0)+12)%12,scale:scales[m[3].toLowerCase()]};
}
function selectedInsert(q?:string) {
  const p=rawOf(S.project); if(!q?.trim()) return p.inserts.find(x=>x.id===U.mixSel);
  const id=q.trim().match(/^(?:insert\s+)?(\d+)$/i); if(id) return p.inserts.find(x=>x.id===+id[1]);
  const name=normal(q), hits=p.inserts.filter(x=>normal(x.name)===name);
  return hits.length===1?hits[0]:undefined;
}
function openPlan(label:string, run:()=>void|Promise<unknown>):EngineerPlan {
  const rev=projectRevision(), at=replacedAtOf();return {answer: 'Open or invoke '+label+' using the existing StinStudio command.',actions:[label],run:async()=>{if(rev!==projectRevision()||at!==replacedAtOf()) fail('The project changed. Plan again.');await run();return 'Invoked '+label+'.';}};
}
function originalStyle(query:string):VocalPreset|null {
  const q=normal(query); let p=styleForQuery(query);
  if(/\bken carson\b|\brage rap\b/.test(q)){const b=VOCAL_PRESETS.find(x=>x.id==='rage');if(b)p={...b,name:'Voltage Lead',desc:'Original tightly tuned, aggressive electronic rap chain',punch:{...b.punch,attack:10,release:95},dirt:b.dirt?{...b.dirt,drive:Math.min(65,(b.dirt.drive??28)+7)}:undefined};}
  else if(/\bautumn\b/.test(q)){const b=VOCAL_PRESETS.find(x=>x.id==='silk');if(b)p={...b,name:'Silk Drift',desc:'Original melodic underground rap chain, smooth tune and soft space',punch:{...b.punch,attack:22,release:125},space:b.space?{...b.space,mix:Math.min(24,(b.space.mix??9)+3)}:undefined};}
  return p;
}
function presetPlan(query:string):EngineerPlan|null {
  const p=originalStyle(query);if(!p)return null;if(!S.catalog)fail('The effect catalog is not ready.');
  return enginePlan('Create '+p.name+' vocal preset',p.desc+'. Creates a new unarmed vocal lane, editable effects, and saves the chain. No recording or microphone required; voice-specific fitting is optional.',()=>{
    const name='Vocals · '+p.name, project=rawOf(S.project), color=FAMILY.vocals;
    const route=routeNewChannels(project,[{name,color}],allocId), insert=route.inserts[0];
    const track={...newTrack(allocId(),project.tracks.length),name,color,insert:insert.id,arm:false,icon:'vocal'};
    const effects=SECTIONS.map(s=>sectionFx(p,s.id,allocId())).filter(f=>f!==null);
    if(!effects.length)fail('No compatible effects are available.');
    const ops:Op[]=[{op:'putInsert',insert:{...plain(insert),fx:[]}},...effects.map((fx,index):Op=>({op:'putFx',insertId:insert.id,fx,index})),{op:'putTrack',track}];
    return {ops,after:()=>setU('mixSel',insert.id),finish:async()=>{try{await be().fxChainSave(insert.id,p.name,false);return p.name+' created and saved. New lane is unarmed; Undo removes the lane.';}catch(e){return p.name+' created. Preset not overwritten: '+String(e);}}};
  });
}
function melodyPlan(q:string):EngineerPlan {
  const explicit=readKey(q), current=songKey(), key=explicit??(current.from!=='none'?{root:current.root,scale:current.scale}:{root:9,scale:2});
  const barMatch=q.match(/\b(\d+)\s*bars?\b/i), bars=barMatch?+barMatch[1]:4;
  if(bars<1||bars>64)fail('Choose 1–64 bars for one new editable pattern; longer sequences can be arranged in several patterns.');
  const cat=S.catalog?.synth;if(!cat?.presets.length)fail('The synth catalog is not ready.');
  const asked=q.match(/\busing\s+(.+)$/i)?.[1]?.trim();
  const chosen=(asked?cat.presets.find(p=>normal(p.name)===normal(asked)):undefined)??cat.presets.find(p=>/pluck|keys|lead/i.test(p.category+' '+p.name))??cat.presets[0];
  if(asked&&normal(chosen.name)!==normal(asked))fail('That synth preset was not found. Ask for a preset from the catalog.');
  const label=bars+'-bar original melody in '+noteNames[key.root]+' '+scaleName(key.scale);
  const seed=crypto.getRandomValues(new Uint32Array(1))[0]||1;
  return enginePlan('Create '+label,label+' on '+chosen.name+'. New pattern and instrument; existing notes are untouched.'+(!explicit&&current.from==='none'?' No project key is set, so this proposes A minor without changing your song key.':''),()=>{
    const p=rawOf(S.project), color=FAMILY.melodic, c=newSynthChannel(cat,allocId(),chosen.name,color);
    const routed=routeNewChannels(p,[{name:'Melody · '+chosen.name,color}],allocId);const ch:Channel={...c,name:'Melody · '+chosen.name,insert:routed.ids[0]};
    const scale=Array.from({length:12},(_,i)=>i).filter(i=>(scaleMask(key.scale)&(1<<i))!==0);let rand=seed;const next=()=>{rand=(Math.imul(rand,1664525)+1013904223)>>>0;return rand/2**32;};
    const pitches=[0,2,4,3,5,2,1,4], notes:Note[]=[];
    for(let bar=0;bar<bars;bar++){
      const offsets=bar%2===0?[0,3,7,10,14]:[0,4,6,11,13];
      for(let i=0;i<offsets.length;i++){const step=bar*16+offsets[i], degree=(bar===bars-1&&i===offsets.length-1?0:(pitches[(i+bar*2)%pitches.length]+(next()>.75?1:0))%scale.length);const n=60+key.root+scale[degree];notes.push({ch:ch.id,step,len:Math.min(3,(offsets[i+1]??16)-offsets[i]),p:n,v:.62+.25*next(),trig:false});}
    }
    const pattern:Pattern={id:allocId(),name:'Engineer melody',color,len:bars*4,minLen:bars*4,bar:4,notes};
    return {ops:[{op:'putInsert',insert:routed.inserts[0]},{op:'putChannel',channel:ch},{op:'putPattern',pattern}],after:()=>{setCurPattern(pattern.id,true);selectChannel(ch.id);A.switchMode(true);}};
  });
}
type RecordingRole = 'Lead' | 'Ad-lib';
const roleName = (role:RecordingRole) => 'Vocal '+role;
const roleSound = (role:RecordingRole):VocalSound => role==='Lead'?'Natural Rap':'Melodic Ad-lib';
function dedicated(p:Project,t:Track):boolean {
  const m=p.inserts.find(x=>x.id===t.insert);
  return !!m&&m.id!==0&&!m.muted&&!t.muted&&t.instrument==null&&p.tracks.filter(x=>x.insert===t.insert).length===1&&
    !p.channels?.some(c=>c.insert===t.insert)&&!p.clips.some(c=>c.insert===t.insert&&p.tracks[c.track]?.id!==t.id);
}
function freshRoleName(p:Project,role:RecordingRole):string {
  const base=roleName(role),used=new Set(p.tracks.map(t=>t.name));
  if(!used.has(base))return base;
  let n=2;while(used.has(base+' take '+n))n++;
  return base+' take '+n;
}
function idleTracking():boolean {
  return !S.transport.playing&&!S.transport.rec&&!S.transport.monitor&&!U.playing&&!U.patPlaying&&!U.previewing;
}
/** A reviewed role-specific workflow: setup is silent; recording is an explicitly
 * separate transport action, never a side effect of an inquiry or speech capture. */
function trackingPlan(roles:RecordingRole[],action:'prepare'|'arm'|'record'|'retake'):EngineerPlan {
  if(!idleTracking())fail('Stop playback, monitoring and recording first. Use a typed Stop recording command if a take is running.');
  if(!S.catalog)fail('The vocal effect catalog is not ready.');
  const p=rawOf(S.project), projectAt=replacedAtOf();
  const chosen=roles.map(role=>{
    const base=p.tracks.filter(t=>t.name===roleName(role));
    if(base.length>1)fail('Several tracks have the same name. Rename them before selecting a recording role.');
    const track=base[0];
    if(track&&!dedicated(p,track))fail('Give '+track.name+' its own unmuted mixer insert before recording.');
    const occupied=track&&p.clips.some(c=>p.tracks[c.track]?.id===track.id);
    if((action==='record'||action==='arm')&&occupied)fail('That lane contains audio. Say Retake '+role+' to preserve it on a separate lane.');
    return {role,track:action==='retake'?undefined:track,name:action==='retake'?freshRoleName(p,role):roleName(role)};
  });
  const label=(action==='prepare'?'Prepare ':action==='arm'?'Arm ':action==='retake'?'Record a fresh take on ':'Record ')+chosen.map(x=>x.name).join(' and ');
  return enginePlan(label,action==='prepare'||action==='arm'
    ? (action==='arm'?'Select and arm only the named lane for a future take. ':'Create or select separate routed vocal lanes with editable live effects. ')+'No microphone, monitoring or recording starts.'
    : 'After Apply, arm only '+chosen[0].name+', check the input and start recording from the playhead. Existing takes stay untouched. '+(action==='retake'?'A new lane uses the role’s original default chain. ':'')+'Push to talk stays off during DAW capture; use the typed Stop recording command or transport Stop.',()=>{
    if(!idleTracking())fail('The transport changed. Stop it before applying this recording plan.');
    const live=rawOf(S.project),created=chosen.filter(x=>!x.track);
    const routing=routeNewChannels(live,created.map(x=>({name:x.name,color:FAMILY.vocals})),allocId);
    const ops:Op[]=[], ids:Track[]=[];let at=0;
    for(const choice of chosen) {
      if(choice.track){ids.push(choice.track);continue;}
      const m=routing.inserts[at++], track:Track={...newTrack(allocId(),live.tracks.length),name:choice.name,color:FAMILY.vocals,insert:m.id,icon:'vocal',arm:false};
      const chain=chainOf(roleSound(choice.role));
      if(!chain.some(f=>f.type==='lyric'))fail('The live vocal tuner is unavailable; no lane was changed.');
      ops.push({op:'putInsert',insert:{...plain(m),eq:{...eqOf(m),on:true,hp:90},fx:[]}},...chain.map((fx,index):Op=>({op:'putFx',insertId:m.id,fx,index})),{op:'putTrack',track});
      ids.push(track);
    }
    const target=ids[0];
    if(action!=='prepare'){
      for(const t of live.tracks.filter(t=>t.arm&&t.id!==target.id))ops.push({op:'putTrack',track:{...plain(t),arm:false}});
      ops.push({op:'putTrack',track:{...plain(target),arm:true}});
    }
    return {ops,after:()=>{setU('mixSel',target.insert);pickVocal(target.id);},finish:async()=>{
      if(action==='prepare'||action==='arm')return label+' complete. Lanes are editable, with no capture; Undo is available for the track edits.';
      const check=await be().getState();
      if(check.transport.playing||check.transport.rec||check.transport.monitor||check.project.tracks.filter(t=>t.arm).length!==1||
        !check.project.tracks.some(t=>t.id===target.id&&t.arm)||replacedAtOf()!==projectAt||check.replacedAt!==projectAt)
        fail('The project or transport changed before recording. No capture started.');
      A.switchMode(false);
      if(!await prepareVocalTransport(target.name,roleSound(roles[0])))fail('The microphone could not be enabled. The prepared lane is retained; no recording started.');
      try {
        const armed=await be().getState();
        if(armed.replacedAt!==projectAt||!armed.project.tracks.some(t=>t.id===target.id&&t.arm)||armed.project.tracks.filter(t=>t.arm).length!==1||armed.transport.playing||!armed.transport.rec||!armed.transport.recAudio||armed.transport.recSource!==-1)fail('The selected lane or transport changed during microphone setup. No take started.');
        await A.play();
        const state=await be().getState();
        if(state.replacedAt!==projectAt||!state.project.tracks.some(t=>t.id===target.id&&t.arm)||!state.transport.playing||!state.transport.rec||!state.transport.recAudio||state.transport.recSource!==-1)fail('The transport did not start audio recording.');
        return 'Recording '+target.name+'. Use Stop recording (typed) or the transport Stop button.';
      }catch(e){
        // If a failed launch partially armed capture, close it rather than report success.
        await be().transportStop().catch(()=>{});setTransport(await be().transportSet({rec:false,monitor:false}));await resync();throw e;
      }
    }};
  });
}
function stopTrackingPlan():EngineerPlan {
  const at=replacedAtOf();
  return {answer:'Stop the current recording and release microphone monitoring. The engine writes the take; no clip is removed.',actions:['Stop recording'],run:async()=>{
    if(at!==replacedAtOf())fail('The project changed. Plan again.');
    const before=await be().getState();
    if(!before.transport.rec&&!before.transport.monitor)fail('No recording or armed microphone to stop.');
    try{await be().transportStop();}finally{setU('playing',false);setTransport(await be().transportSet({rec:false,monitor:false}));await resync();}
    const after=await be().getState();
    if(after.transport.playing||after.transport.rec||after.transport.monitor)fail('The transport did not fully release input.');
    return before.transport.playing&&before.transport.rec ? 'Recording stopped and microphone monitoring released. The engine completed its stop operation.' : 'Recording disarmed and microphone monitoring released.';
  }};
}
export function localPlan(query:string, commands:readonly Cmd[], directModelAction=false):EngineerPlan|null {
  const raw=query.trim(),q=normal(raw); if(!q)return null;
  if(/^(?:prepare|set up|setup|create) (?:my |the )?(?:vocal )?(?:lead(?: vocals?)? and (?:separate )?(?:ad libs|adlibs))$/.test(q))return trackingPlan(['Lead','Ad-lib'],'prepare');
  const tracking=q.match(/^(prepare|set up|setup|arm|record|start recording|retake) (?:my |the )?(?:vocal )?(lead(?: vocals?)?|ad libs?|adlibs?)$/);
  if(tracking)return trackingPlan([tracking[2].startsWith('lead')?'Lead':'Ad-lib'], tracking[1]==='retake'?'retake':tracking[1]==='arm'?'arm':tracking[1]==='record'||tracking[1]==='start recording'?'record':'prepare');
  if(/^(?:record|start recording|start the take)$/.test(q)){
    const armed=S.project.tracks.filter(t=>t.arm);
    if(armed.length!==1||!['Vocal Lead','Vocal Ad-lib'].includes(armed[0].name))fail('Choose Record lead or Record ad-libs, or arm the named lane before starting.');
    return trackingPlan([armed[0].name==='Vocal Lead'?'Lead':'Ad-lib'],'record');
  }
  const select=q.match(/^select (?:my |the )?(?:vocal )?(lead(?: vocals?)?|ad libs?|adlibs?)$/);
  if(select){
    const role:RecordingRole=select[1].startsWith('lead')?'Lead':'Ad-lib',p=rawOf(S.project),hits=p.tracks.filter(t=>t.name===roleName(role)&&dedicated(p,t));
    if(hits.length!==1)fail('Prepare '+role+' first, so it has a unique editable lane.');
    return openPlan('Select '+hits[0].name,()=>{setU('mixSel',hits[0].insert);pickVocal(hits[0].id);});
  }
  if(/^(?:stop recording|stop the take|finish recording)$/.test(q))return stopTrackingPlan();
  if(/^(?:find|detect|analyze|analyse) (?:the )?(?:beat |song )?key$/.test(q))return openPlan('Tempo / key analysis',()=>{const clips=S.project.clips.filter(c=>c.kind==='audio'&&U.sel.includes(c.id));A.openMusicAnalysis(clips.length===1?{clipId:clips[0].id}:{});});

  if(/^(?:can i|how (?:do|can) i)\b/.test(q)&&/\bvocal preset\b/.test(q)&&/\b(before|without) (?:recording|a recording)\b/.test(q))return {answer:'Yes. Ask for an original vocal preset in the style you want and apply the reviewed plan. It creates an unarmed lane with an editable effect chain and saves the preset without recording. Voice-specific fitting is optional later.'};
  if(/^ops\s+\[/i.test(raw)){
    let ops:unknown;try{ops=JSON.parse(raw.slice(raw.indexOf('[')));}catch{fail('The proposed operation JSON is invalid. No edit made.');}
    if(!Array.isArray(ops)||!ops.length||ops.length>200)fail('Invalid operation batch.');
    const known=new Set(Object.keys(schemaOps));
    for(const x of ops){
      if(!x||typeof x!=='object'||typeof x.op!=='string'||!known.has(x.op))fail('Unknown engine operation. No edit made.');
      // File imports, deletion of audio sources, plugin loading, microphone arming and device changes
      // must use their own explicit native workflows rather than an arbitrary generated payload.
      if(['putSource','removeSource'].includes(x.op)||/(?:"arm"\s*:\s*true|"(?:kind|type)"\s*:\s*"plugin"|"(?:path|file)"\s*:)/i.test(JSON.stringify(x)))fail('Use the explicit import, record or plugin workflow for that operation.');
    }
    const checked=ops as Op[];
    return enginePlan('Apply '+checked.length+' engine operations', 'Atomic, undoable changes using the current native operation grammar: '+checked.map(o=>o.op).join(', '),()=>({ops:checked}));
  }

  const tempo=raw.match(/^(?:set\s+|change\s+|make\s+|speed\s+(?:it\s+)?up\s+to\s+)?(?:the\s+)?(?:tempo|bpm)\s*(?:to\s*)?(\d+(?:\.\d+)?)\s*(?:bpm)?$/i)||raw.match(/^(?:set|change|make|speed up|speed it up)\s+(?:it\s+)?(?:to\s+)?(\d+(?:\.\d+)?)\s*bpm$/i);
  if(tempo){const bpm=+tempo[1];if(bpm<20||bpm>999)fail('Tempo must be between 20 and 999 BPM.');return enginePlan('Set tempo to '+bpm+' BPM','Change the project tempo, keeping the existing arrangement.',()=>({ops:[{op:'setBpm',bpm}]}));}
  if(/^(?:set |change |make )?(?:the |song |project )?key\b/.test(q)){const k=readKey(raw);if(!k)fail('Choose a key such as A minor.');return enginePlan('Set song key to '+noteNames[k.root]+' '+scaleName(k.scale),'Change the song scale guide, not the existing recorded audio.',()=>({ops:[setKeyOp(k.root,k.scale)]}));}
  // An octave reverb is a send effect, never an insert that transposes the original vocal.
  const octave=raw.match(/^(?:add|create|make|apply|set up)\s+(?:an?\s+)?(?:parallel\s+)?(?:octave[- ]up|octave|shimmer)\s+reverb(?:\s+(?:send|return))?(?:\s+(?:to|on|for)\s+(?:the\s+)?(.+))?$/i);
  if(octave){
    const source=selectedInsert(octave[1]);
    if(!source||source.id===0)fail('Choose the vocal mixer insert by name or select it first.');
    if(!S.catalog)fail('The effect catalog is not ready.');
    return enginePlan('Add '+OCTAVE_RETURN+' return', 'A separate +12 semitone Lyric Voice → 100% wet filtered Reverb mixer send for '+source.name+'. Existing dry effects, take, level and routing stay untouched. Blend with the send gain; mute the return for dry-only.',()=>{
      const plan=octaveReturnPlan(rawOf(S.project), S.catalog!, source.id, allocId);
      return {ops:plan.ops,after:()=>setU('mixSel',plan.returnId)};
    });
  }
  if(/^(?:vocal preset |create |make |build |give me )/.test(q)&&/\b(preset|vocal|vocal effects)\b/.test(q)&&!/^how/.test(q)){const p=presetPlan(raw);if(p)return p;}
  if(/^(?:melody|compose melody|create |make |generate |write |give me )/.test(q)&&/\bmelody\b/.test(q))return melodyPlan(raw);
  if(/^(?:add|create|make|new)\s+(?:an?\s+)?(?:empty\s+)?track\b/.test(q)){const name=cleanName(raw.replace(/^(?:add|create|make|new)\s+(?:an?\s+)?(?:empty\s+)?track(?:\s+(?:called|named))?\s*/i,'')||'New track');return enginePlan('Add track '+name,'Add one unarmed empty arrangement track.',()=>{const p=rawOf(S.project),r=routeNewChannels(p,[{name,color:FAMILY.fx}],allocId);return{ops:[{op:'putInsert',insert:r.inserts[0]},{op:'putTrack',track:{...newTrack(allocId(),p.tracks.length),name,insert:r.ids[0]}}]};});}
  const addSynth=raw.match(/^(?:add|create)\s+(?:a\s+)?(?:synth|instrument)\s+(.+)$/i);
  if(addSynth){const catalog=S.catalog?.synth,p=catalog?.presets.find(p=>normal(p.name)===normal(addSynth[1]));if(!catalog||!p)fail('Synth preset not found. Use the exact name from The Stash.');return enginePlan('Add synth '+p.name,'Add a new routed instrument channel, leaving existing channels unchanged.',()=>{const ch=newSynthChannel(catalog,allocId(),p.name,FAMILY.melodic),r=routeNewChannels(rawOf(S.project),[ch],allocId);return{ops:[{op:'putInsert',insert:r.inserts[0]},{op:'putChannel',channel:{...ch,insert:r.ids[0]}}],after:()=>selectChannel(ch.id)};});}
  const add=raw.match(/^(?:add|insert|put)\s+(?:an?\s+)?(?:effect\s+)?(.+?)(?:\s+(?:to|on)\s+(?:the\s+)?(.+))?$/i);
  if(add){const catalog=S.catalog, k=Object.keys(catalog?.types??{}).find(k=>k!=='plugin'&&(normal(k)===normal(add[1])||normal(catalog!.types[k as AnyBuiltinKind]?.name??'')===normal(add[1])));if(k&&catalog){const m=selectedInsert(add[2]);if(!m)fail('Choose a unique mixer insert name or ID.');return enginePlan('Add '+catalog.types[k as AnyBuiltinKind]!.name+' to '+m.name,'Insert the built-in effect using the actual engine catalog.',()=>({ops:[{op:'putFx',insertId:m.id,fx:newFx(catalog,allocId(),k as AnyBuiltinKind,S.project.bpm)}]}));}}
  const param=raw.match(/^set\s+effect\s+(\d+)\s+(\S+)\s+(-?\d+(?:\.\d+)?)$/i);
  if(param){const id=+param[1],v=+param[3],m=S.project.inserts.find(m=>m.fx.some(f=>f.id===id)),f=m?.fx.find(f=>f.id===id),def=f&&S.catalog?.types[f.type]?.params.find(p=>p.id===param[2]);if(!m||!f||!def)fail('That effect or parameter ID does not exist.');if(v<def.min||v>def.max)fail('Value outside '+def.min+'–'+def.max+' '+def.unit+'.');return enginePlan('Set '+m.name+' '+def.label+' to '+v+' '+def.unit,'Change just this actual parameter.',()=>({ops:[{op:'putFx',insertId:m.id,fx:{...plain(f),params:{...plain(f.params),[def.id]:v}}}]}));}
  if(/^(?:play|start playback)$/.test(q))return openPlan('Play',()=>A.play());
  if(/^(?:stop|stop playback)$/.test(q))return openPlan('Stop',()=>A.stop());
  if(/^(?:open|show) mixer$/.test(q))return openPlan('Mixer',showMixer);
  if(/^(?:find|scan for) clashes$/.test(q))return openPlan('Find Clashes',findClashes);
  if(q==='undo')return openPlan('Undo',A.undo);if(q==='redo')return openPlan('Redo',A.redo);
  const search=raw.match(/^(?:find|search(?: for)?)\s+(?:a\s+)?(?:sound\s+)?(.+)$/i);if(search&&!/^find clashes$/i.test(raw)){return openPlan('Find '+search[1],async()=>{await openNebula();setNebQuery(search[1]);});}
  const exact=normal(raw.replace(/^menu\s+/i,'').replace(/^(?:open|show|go to)\s+/i,'')).trim();
  const candidates=commands.filter(c=>!c.disabled&&!/engineer|external ai|ask ai|push to talk/i.test(c.label));
  const matches=candidates.filter(c=>[c.label,[c.menu,c.sub,c.label].filter(Boolean).join(' > ')].some(s=>normal(s)===exact));
  if(matches.length===1){const c=matches[0];return openPlan([c.menu,c.sub,c.label].filter(Boolean).join(' → '),c.act);}
  if(matches.length>1&&directModelAction)fail('Several commands have that name; use the full menu path.');
  if(directModelAction)return null;
  if(/\b(what|how|where|why|which|can|list|explain|tell me)\b/.test(q)){
    if(/\b(tempo|bpm|key|tracks|pattern|inserts)\b/.test(q)&&/\b(current|project|song|this)\b/.test(q)){const p=S.project;return{answer:'Current project: '+p.bpm+' BPM; '+(p.key==null?'no explicit key':noteNames[p.key]+' '+(p.scale===2?'minor':'major'))+'; '+p.tracks.length+' tracks, '+p.patterns.length+' patterns, '+p.inserts.length+' mixer inserts.'};}
    const c=[...TOUR_CHAPTERS].map(c=>({c,score:overlap(raw,[c.title,c.search,c.where].join(' '))})).sort((a,b)=>b.score-a.score)[0];
    if(c?.score>=2)return{answer:c.c.title+'\n'+c.c.where+'\n'+[...c.c.steps,...c.c.advanced].map(x=>'• '+x).join('\n')};
  }
  return null;
}
function modelContext(query:string,commands:readonly Cmd[],schema:Record<string,unknown>):{instructions:string,prompt:string} {
  const p=rawOf(S.project),cat=S.catalog;
  const relevant=commands.filter(c=>!c.disabled&&!/engineer|external ai|ask ai|push to talk/i.test(c.label)).map(c=>({path:[c.menu,c.sub,c.label].filter(Boolean).join(' > '),rank:overlap(query,[c.menu,c.sub,c.label].join(' '))})).sort((a,b)=>b.rank-a.rank).slice(0,18).map(c=>c.path);
  const chapters=TOUR_CHAPTERS.map(c=>({c,score:overlap(query,c.title+' '+c.search)})).sort((a,b)=>b.score-a.score).slice(0,3).map(({c})=>({title:c.title,where:c.where,steps:c.steps,advanced:c.advanced}));
  const fx=Object.entries(cat?.types??{}).filter(([id])=>id!=='plugin').map(([id,t])=>id+'='+t?.name).join(', ');
  const synths=(cat?.synth.presets??[]).map(s=>({name:s.name,score:overlap(query,s.name+' '+s.category)})).sort((a,b)=>b.score-a.score).slice(0,16).map(p=>p.name);
  const inserts=[...p.inserts].sort((a,b)=>Number(b.id===U.mixSel)-Number(a.id===U.mixSel)+overlap(query,b.name)-overlap(query,a.name)).slice(0,10).map(m=>({id:m.id,name:m.name,fx:m.fx.map(f=>({id:f.id,type:f.type,params:Object.keys(f.params).slice(0,16)}))}));
  const relevantOps=Object.entries(schemaOps).map(([op,example])=>({op,example,score:overlap(query,op+' '+JSON.stringify(example).slice(0,500))})).sort((a,b)=>b.score-a.score).slice(0,5);
  const pickState = p.patterns.filter(x=>x.id===U.pat || overlap(query,x.name)>0).slice(0,2).map(x=>({...x,notes:x.notes.slice(0,40)}));
  const instructions='You are StinStudio’s private built-in studio engineer. Use only the supplied app facts. Do not output placeholder words NUMBER, NAME, TYPE, PARAM_ID or IDs when an actual value is known. For example use tempo 145, not adjust tempo NUMBER 145. For a request to change the DAW, return actions using this exact grammar (one complete string each): tempo NUMBER; key A minor; add track NAME; add synth EXACT PRESET; add effect EXACT EFFECT ID to INSERT_ID; set effect FX_ID PARAM_ID VALUE; melody N bars in A minor using EXACT SYNTH PRESET (omit using if not specified); vocal preset STYLE; find SOUND; detect beat key; prepare lead and adlibs; select lead; select adlibs; arm lead; arm adlibs; start recording; record lead; record adlibs; retake lead; retake adlibs; stop recording; play; stop; undo; redo; menu EXACT FULL MENU PATH; ops JSON_ARRAY for operations in the provided native schema, use exact live IDs, keep unrelated fields, note times use sixteenths, project times beats. For new IDs use nextId and count upward. Prefer one atomic ops batch for related edits. Actions are user-reviewed and validated, never say already executed. For questions answer using the feature knowledge and project context, never invent private data or features. If uncertain ask a specific question. Original notes and original sound-design recipes only, no reconstruction of protected songs; do not suggest installing paid tools. Use current key when appropriate. No actions for explanations. No shell, paths, or network requests.';
  return{instructions,prompt:JSON.stringify({question:query,previousConversation:assistantHistory().slice(-3).map(x=>({question:x.question.slice(0,500),answer:x.answer.slice(0,700)})),project:{bpm:p.bpm,key:p.key,scale:p.scale,selectedInsert:U.mixSel,nextId:p.nextId,patterns:pickState,tracks:p.tracks.slice(0,20).map(t=>({id:t.id,name:t.name,insert:t.insert})),inserts},effectCatalog:fx,synthPresets:synths,vocalStyles:VOCAL_PRESETS.map(x=>x.name),menuCommands:relevant,operationGrammar:relevantOps,units:schema.units,featureKnowledge:chapters,matchingShortcuts:shortcuts().filter(([s])=>overlap(query,s)>0).slice(0,8)})};
}
export async function reasonStudio(query:string,commands:readonly Cmd[]):Promise<EngineerPlan> {
  // Common compound requests work even when no language model is installed.
  // Split only explicit action conjunctions, never arbitrary prose or a named preset.
  const parts=query.trim().split(/\s*(?:;|\band then\b|\bthen\b|\band\b(?=\s+(?:set|change|make|create|add|find|open|show|give|generate|write|play|stop)\b))\s*/i);
  if(parts.length>1&&parts.length<=8&&!/^(?:what|how|where|why|which|can i|could i|does|is|are|should i|explain|tell me)\b/i.test(query.trim())){
    let plans:EngineerPlan[]=[];
    try{plans=parts.map(q=>localPlan(q,commands,true)).filter((p):p is EngineerPlan=>!!p?.run);}catch{plans=[];}
    if(plans.length===parts.length){
      const rev=projectRevision(),at=replacedAtOf();
      return{answer:'Review '+plans.length+' local DAW actions.',actions:plans.flatMap(p=>p.actions??[]),run:async()=>{if(rev!==projectRevision()||at!==replacedAtOf())fail('Project changed; plan again.');const done:string[]=[];for(const part of parts){try{const p=localPlan(part,commands,true);if(!p?.run)fail('Unsupported action: '+part);done.push(await p.run());}catch(e){return done.join('\n')+'\nStopped: '+String(e)+' (no further actions run).';}}return done.join('\n');}};
    }
    // Do not silently interpret only the first part of a multi-step request.
  }else{
    const direct=localPlan(query,commands);if(direct)return direct;
  }
  let schema:Record<string,unknown>={};try{schema=await be().studioSchema();schemaOps=(schema.ops&&typeof schema.ops==='object')?schema.ops as Record<string,unknown>:{};}catch{schemaOps={};}
  const {instructions,prompt}=modelContext(query,commands,schema);
  let result:{answer:string;actions:string[]};try{result=await be().studioReason(instructions,prompt);}catch(e){return{answer:'The local reasoning model is unavailable for this request. Direct DAW commands and feature help are still available. '+String(e).replace(/^Error: /,'')}};
  if(typeof result.answer!=='string'||!Array.isArray(result.actions)||result.actions.some(a=>typeof a!=='string'))fail('Invalid model plan. No changes made.');
  // A factual question must never turn into an edit even if the language model hallucinates actions.
  if(!result.actions.length||/^(?:what|how|where|why|which|who|when|can i|could i|do i|does|is|are|should i|explain|tell me)\b/i.test(query.trim()))return{answer:result.answer};
  if(result.actions.length>20)fail('Break this large plan into a few reviewed sections. No changes made.');
  const rev=projectRevision(),at=replacedAtOf(),actions=result.actions;
  // Every action must resolve against the current, real DAW. Later actions are
  // compiled again after earlier edits; missing or ambiguous commands stop safely.
  if(!localPlan(actions[0],commands,true)?.run)fail('The proposed action is not supported by the current DAW. No changes made.');
  return{answer:result.answer,actions,run:async()=>{if(rev!==projectRevision()||at!==replacedAtOf())fail('Project changed; plan again.');const done:string[]=[];for(const action of actions){try{const next=localPlan(action,commands,true);if(!next?.run)fail('Unsupported action: '+action);done.push(await next.run());}catch(e){return done.join('\n')+'\nStopped: '+String(e)+' (no further actions run).';}}return done.join('\n');}};
}
