import { For, Show } from 'solid-js';
import { Portal } from '@solidjs/web';
import { createSignal, effect, onCleanup } from '../lib/reactive';
import { BrandLockup } from '../ui/Logo';
import { modal } from '../ui/modal';
import { DialogBoundary } from '../ui/PanelBoundary';
import { U } from '../state/ui';
import { S } from '../state/store';
import { createLessonPlayer, LESSON_IDS, type LessonId, type LessonSide } from '../lib/lessonAudio';
import './ProductionLessons.css';

const issues: Record<LessonId,{name:string;sub:string;body:string;a:string;b:string;tip:string;diagram:string;source?:string;practice?:string}> = {
 gain:{name:'leave room',sub:'01 / gain staging',body:'Balance the faders before adding effects. Keep the input to each processor below its overload point; faders alone cannot undo distortion that already happened.',a:'overloaded input',b:'clean input',tip:'Hear the rough peaks become clean. These two examples are level-matched, so louder is not the answer.',diagram:'Waveform exceeds the clipping ceiling, then fits below it.',practice:'Set source and track levels before the first effect. Watch input/output meters and check bypass at equal level.'},
 mask:{name:'make space',sub:'02 / frequency masking',body:'Sounds with overlapping frequencies can hide one another. Choose a complementary sound, octave or voicing first; use EQ only if the arrangement still clashes.',a:'crowded register',b:'separated register',tip:'Listen for the second tone emerging, instead of turning everything up.',diagram:'Two overlapping frequency bands separate into distinct spaces.',practice:'Move a competing part into another octave or choose a different patch. Search for EQ if it still masks another sound.'},
 monitor:{name:'turn it down',sub:'03 / monitoring',body:'Mix at a comfortable conversational listening level; check briefly at other levels. Loudness can flatter a mix and fatigue your ears. The quieter sample is not necessarily a better mix.',a:'higher demo level',b:'lower demo level',tip:'Keep your physical output comfortable. The examples are deliberately limited; adjust your monitor knob yourself.',diagram:'Two speaker meters show different listening levels.',practice:'Lower the physical monitor volume, identify the leading elements, and make small fader adjustments.'},
 duck:{name:'give the kick room',sub:'04 / sidechain',body:'A sidechain uses one signal to control another. Here the kick briefly ducks the sustained bass so its attack has space. Adjust amount and release to fit the groove.',a:'kick and bass overlap',b:'kick ducks bass',tip:'Hear the bass recover after each kick. Ducking is a creative choice, not a requirement for every mix.',diagram:'Kick pulses trigger gain dips in the bass envelope.',practice:'Search effects for sidechain or ducking. Choose moderate depth and listen to release against the kick.'},
 mono:{name:'check both sides',sub:'05 / mono compatibility',body:'Sum left and right to mono. Opposite-polarity or time-shifted layers can partially cancel. Investigate the source, timing and stereo processing; a polarity flip is not a universal fix.',a:'cancellation in mono',b:'aligned in mono',tip:'Both examples are mono sums. The quiet common tone stays; the cancelled layer returns in B.',diagram:'Opposite-polarity waves cancel; aligned waves reinforce.',practice:'Search for stereo utility or mono. Check the sum; if an element disappears, investigate its duplicate layers and effects.'},
 crush:{name:'break the signal',sub:'06 / sample-rate automation',body:'Sample-and-hold reduction keeps a signal value for longer, producing intentional aliasing and texture. Sweep the rate downward near a transition, then restore full resolution for contrast.',a:'full resolution',b:'rate falls and resets',tip:'This changes the effect rate, not the song sample rate, bit depth or pitch. Try Patina’s Digital / Sample rate or Contour’s crush-rate lane.',diagram:'A smooth signal turns into coarse steps before returning to full resolution.',source:'A producer.space reference on 2hollis illustrates this sample-rate sweep; original lab tones, no song or artist recording.',practice:'Automate Patina’s Digital sample-rate control or Contour’s crush-rate lane, then reset to full resolution before the next section.'},
 swing:{name:'off the grid',sub:'07 / swing and pocket',body:'Push alternate subdivisions later while keeping the anchor drums steady. Swing is not random timing: the repeated timing relationship creates the pocket.',a:'straight subdivisions',b:'delayed off-beats',tip:'Listen to the hats in relation to the kick; the kick and backbeat stay put.',diagram:'A straight grid of hats becomes alternating short and long gaps.',source:'Bonobo, on controlling the push and pull of drums (studio interview). Dilla-inspired swing is a broader beatmaking tradition, not a copied pattern.',practice:'In the piano roll, turn off snap temporarily and nudge alternate hats later. Compare against the original pattern; keep the anchors steady.'},
 chop:{name:'flip the source',sub:'08 / sample slicing',body:'Divide your own recording into short fragments and resequence them. A change in order and repetition can transform the rhythm without needing new material.',a:'original slice order',b:'reordered slices',tip:'Same four original tone fragments, a different sequence. Use recordings you own or are licensed to sample.',diagram:'Four numbered slices are rearranged into a new order.',source:'Flying Lotus describes how faster sampling and chopping changed his studio process (BBC interview).',practice:'Search instruments for slicer or sampler. Load your own cleared audio, mark distinct transients, then trigger the slices in a new order.'},
 sweep:{name:'open the ceiling',sub:'09 / filter automation',body:'Automate the low-pass cutoff to expose more upper harmonics over time. Reset the filter intentionally to make the next phrase feel distinct.',a:'fixed low-pass',b:'opening cutoff',tip:'The brightness moves, not the source pitch. Resonance and timing change the character.',diagram:'The filter opens from a low cutoff into higher frequencies.',source:'Guy Lawrence of Disclosure demonstrates automated filter sweeps in his Studio Secrets tutorial (20:00).',practice:'Search effects for Auto Filter. Choose low-pass, automate cutoff across two bars, then audition the return to the next phrase.'},
 harmonics:{name:'sub you can hear',sub:'10 / bass harmonics',body:'A pure sub can disappear on small speakers. Add restrained upper harmonics, rather than only boosting the fundamental. Keep the clean low end intact.',a:'pure sub',b:'sub with harmonics',tip:'The added higher tones help the bass translate. This is an additive approximation of saturation, not a native plugin render.',diagram:'One low spectral peak gains smaller harmonic peaks above it.',source:'Flava D discusses bass wave-shaping and distortion in her producer interview; the 808 bass tutorials cover translation.',practice:'Search for saturation or distortion; blend gradually on a bass sound and compare with the bypass at equal loudness. Check on small speakers.'},
 glide:{name:'slide with intent',sub:'11 / 808 pitch glide',body:'A monophonic pitch glide moves continuously between two pitches. Use it to connect notes selectively; sustained low frequencies need room and a clean release.',a:'immediate pitch',b:'120 ms glide',tip:'The target pitch is identical. The attack path is the only difference.',diagram:'A note jumps to its target, or bends smoothly into it.',source:'Kenny Beats discusses the role of 808 bass in contemporary rap production; this is an independent portamento exercise.',practice:'On a suitable monophonic synth bass, increase glide/portamento slightly and use overlapping notes. Confirm the final pitch.'},
 echo:{name:'let it echo',sub:'12 / dub delay',body:'A send can carry a short sound into rhythmic echoes while the original remains clear. Feedback determines how long those repeats survive; filter the return to prevent buildup.',a:'dry stab',b:'stereo repeats',tip:'Hear a single hit become a spacious rhythm. Keep repeat levels below the original.',diagram:'A dry transient gains alternating, decaying stereo echoes.',source:'Seekersinternational describe dub arrangements where elements drop into delays; El Choop discusses rhythmic echo and feedback.',practice:'Add a delay to a send or effect path, choose a rhythmic time and moderate feedback, then automate a short send throw.'},
 parallel:{name:'weight without squash',sub:'13 / parallel compression',body:'Blend a compressed copy with the dry signal to lift lower-level detail without removing the entire transient. Adjust the wet level, then compare at equal loudness.',a:'dry percussion',b:'dry plus compressed',tip:'Listen to the tail and texture under the attack, instead of treating the loudest version as best.',diagram:'The transient remains while a parallel compressed envelope thickens its tail.',source:'Rudimental describe blending clean and compressed layers in a studio interview.',practice:'Use a parallel effect rack or a compressor on a duplicate path. Set a strong but controlled compression on the wet path, then blend in slowly.'},
 width:{name:'wide, not hollow',sub:'14 / stereo layering',body:'Keep an anchor in the centre and use different supporting takes or slightly different timbres left and right. Avoid simply inverting polarity to manufacture width.',a:'centred layers',b:'distinct stereo layers',tip:'Use headphones or stereo speakers, then check mono. The anchor remains centred; this is a synthetic illustration, not a vocal recording.',diagram:'Two layers move outward around a stable centre signal.',source:'Vocal producer Austen Jux-Chandler discusses separate takes, doubles and positioning backing layers in an interview.',practice:'Pan two distinct supporting takes apart. Keep your lead centred and check the blend with a mono monitor.'},
 space:{name:'leave a pocket',sub:'15 / arrangement space',body:'Contrast comes from removing as much as adding. Leave a gap in a repeating element while the pulse continues, so the return has a reason to matter.',a:'continuous stabs',b:'intentional rests',tip:'Notice the negative space; the kick and bass do not change.',diagram:'A repeating layer has planned gaps while the underlying rhythm continues.',source:'Bored Lord describes intentionally stretching club arrangements beyond expected buildup formulas.',practice:'Mute a nonessential layer for one phrase, keep the anchors, and listen to the re-entry. Avoid adding a riser just to fill the gap.'},
 envelope:{name:'shape the touch',sub:'16 / synth envelope',body:'Attack controls how fast a note rises. Release controls how it fades after the gate closes. The same oscillator can feel like a stab or a gentle swell.',a:'fast attack',b:'slow attack and tail',tip:'Listen for the change in articulation, not a different oscillator or pitch.',diagram:'A short, sharp amplitude envelope contrasts with a slower rise and fall.',practice:'Search for a wavetable synth (Signalcut), hold the same note, and compare the amplifier envelope attack and release. Check that tails do not collide.'},

};

const chapters: {label:string;ids:LessonId[]}[]=[
 {label:'mix foundations',ids:['gain','mask','monitor','mono','parallel','width']},
 {label:'drums & bass',ids:['duck','swing','harmonics','glide']},
 {label:'sound design',ids:['crush','chop','sweep','envelope']},
 {label:'arrangement & space',ids:['echo','space']},
];
const genres:Record<LessonId,string>={
 gain:'all genres',mask:'all genres',monitor:'all genres',mono:'all genres',
 duck:'house · techno · bass music',crush:'experimental · electronic · glitch',
 swing:'hip-hop · house · garage · funk',chop:'hip-hop · house · sampling',
 sweep:'house · techno · dance',harmonics:'trap · hip-hop · bass music',
 glide:'trap · drill · hip-hop',echo:'dub · dub techno · reggae · house',
 parallel:'hip-hop · pop · house · drums',width:'pop · r&b · vocals · electronic',
 space:'house · garage · hip-hop · dance',envelope:'synthesis · acid house · techno · ambient',
};
const chapterOrder=chapters.flatMap(c=>c.ids);
const numberFor=(x:LessonId)=>String(chapterOrder.indexOf(x)+1).padStart(2,'0');
function ExtraPlate(p:{id:LessonId;b:boolean}){
 const b=()=>p.b;
 return <>
 <Show when={p.id==='swing'}><text x="32" y="79" class="lesson-plate-note">anchor</text><text x="32" y="167" class="lesson-plate-note">hats</text><path d="M35 104H405M35 190H405" class="lesson-axis"/><For each={[0,1,2,3,4,5,6,7]}>{i=><><path d={`M${44+i*49} 86V195`} class="lesson-axis"/><rect x={44+i*49} y="92" width="5" height={i%2===0?22:0} class="lesson-ink"/><rect x={44+i*49+(b()&&i%2?13:0)} y="174" width="9" height="22" class="lesson-accent"/></>}</For><text x="35" y="231" class="lesson-plate-note">{b()?'late off-beats / same anchor':'even subdivisions'}</text></Show>
 <Show when={p.id==='chop'}><For each={b()?[0,2,1,0]:[0,1,2,3]}>{(n,i)=><><rect x={32+i()*95} y="70" width="86" height="120" class={n%2?'lesson-accent':'lesson-ink'}/><path d={`M${40+i()*95} 130q12 -${30+n*4} 24 0t24 0t24 0`} fill="none" stroke="var(--lesson-paper)" stroke-width="3"/><text x={63+i()*95} y="92" class="lesson-plate-stamp">{n+1}</text></>}</For><text x="32" y="223" class="lesson-plate-note">{b()?'new order / same source':'original slice order'}</text></Show>
 <Show when={p.id==='sweep'}><path d="M33 208H406M33 208V52" class="lesson-axis"/><path d="M34 71H117Q140 71 158 111L208 206" class="lesson-secondary"/><path d={b()?'M34 71H306Q338 71 358 112L405 208':'M34 71H117Q140 71 158 111L208 206'} class="lesson-line"/><text x="33" y="232" class="lesson-plate-note">{b()?'cutoff opens → high':'fixed cutoff'}</text></Show>
 <Show when={p.id==='harmonics'}><path d="M34 208H407M34 208V53" class="lesson-axis"/><rect x="80" y="59" width="27" height="149" class="lesson-ink"/><For each={[0,1,2]}>{i=><rect x={165+i*72} y={208-(b()?70-i*19:0)} width="19" height={b()?70-i*19:0} class="lesson-accent"/>}</For><text x="75" y="230" class="lesson-plate-note">55 hz</text><text x="165" y="230" class="lesson-plate-note">harmonics →</text></Show>
 <Show when={p.id==='glide'}><path d="M36 204H406M36 204V48M36 91H406M36 172H406" class="lesson-axis"/><path d={b()?'M38 172H78Q103 172 137 91H406':'M38 172H78V91H406'} class="lesson-line"/><text x="35" y="231" class="lesson-plate-note">{b()?'continuous pitch ramp':'instant pitch jump'}</text></Show>
 <Show when={p.id==='echo'}><path d="M36 116H407M36 187H407" class="lesson-axis"/><text x="24" y="87" class="lesson-plate-note">l</text><text x="24" y="158" class="lesson-plate-note">r</text><For each={[0,1,2,3]}>{i=><><rect x={54+i*83} y={116-(i===0?58:b()?40-i*9:0)} width="12" height={i===0?58:b()?40-i*9:0} class="lesson-ink"/><rect x={60+i*90} y={187-(i===0?58:b()?39-i*8:0)} width="12" height={i===0?58:b()?39-i*8:0} class="lesson-accent"/></>}</For><text x="35" y="230" class="lesson-plate-note">{b()?'fading reflections':'dry hit only'}</text></Show>
 <Show when={p.id==='parallel'}><path d="M35 210H406" class="lesson-axis"/><path d="M35 210L51 56Q66 161 126 195T404 210" class="lesson-line"/><Show when={b()}><path d="M35 210L54 91Q91 108 132 145T404 201" class="lesson-secondary"/></Show><text x="35" y="231" class="lesson-plate-note">{b()?'dry attack + lifted detail':'dry transient'}</text></Show>
 <Show when={p.id==='width'}><path d="M46 145H397M220 72V205" class="lesson-axis"/><circle cx="220" cy="145" r="30" class="lesson-ink"/><circle cx={b()?92:190} cy="145" r="20" class="lesson-accent"/><circle cx={b()?348:250} cy="145" r="20" class="lesson-accent"/><text x="44" y="197" class="lesson-plate-note">l</text><text x="385" y="197" class="lesson-plate-note">r</text><text x="35" y="231" class="lesson-plate-note">centre stays anchored</text></Show>
 <Show when={p.id==='space'}><text x="35" y="68" class="lesson-plate-note">layer</text><text x="35" y="155" class="lesson-plate-note">anchor</text><For each={[0,1,2,3,4,5,6,7]}>{i=><><rect x={35+i*47} y="81" width="36" height="44" class={b()&&i>=4?'lesson-dim':'lesson-accent'}/><rect x={35+i*47} y="167" width="36" height="26" class="lesson-ink"/></>}</For><text x="35" y="231" class="lesson-plate-note">{b()?'leave a gap / keep the pulse':'everything repeats'}</text></Show>
 <Show when={p.id==='envelope'}><path d="M35 209H405M35 209V52" class="lesson-axis"/><path d={b()?'M36 209L126 62H245L405 209':'M36 209L54 62H337L405 209'} class="lesson-line"/><text x="35" y="231" class="lesson-plate-note">{b()?'slow attack / release':'fast attack / short release'}</text></Show>
 </>;
}
function ComicPlate(p:{id:LessonId; side:LessonSide|null}) {
 const b=()=>p.side==='b';
 return <svg class="lesson-plate" viewBox="0 0 440 256" role="img" aria-label={issues[p.id].diagram}>
   <defs><pattern id="lesson-dots" width="9" height="9" patternUnits="userSpaceOnUse"><circle cx="2" cy="2" r="1.2" fill="currentColor" opacity=".18"/></pattern></defs>
   <rect x="0" y="0" width="440" height="256" fill="url(#lesson-dots)"/>
   <path d="M10 8L432 4 427 244 13 250Z" fill="none" stroke="currentColor" stroke-width="2"/>
   <path d="M18 13L168 11 165 37 20 39Z" class="lesson-ink"/>
   <text x="28" y="30" class="lesson-plate-stamp">signal study / {b()?'b':'a'}</text>
   <Show when={p.id==='gain'}>
     <path d="M38 49H403M38 207H403" stroke="currentColor" stroke-width="2" stroke-dasharray="5 5"/><text x="34" y="232" class="lesson-plate-note">{b()?'room for peaks':'flattened peaks = clipping'}</text>
     <path d={b()?'M36 128Q56 61 77 128T119 128T161 128T203 128T245 128T287 128T329 128T371 128T407 128':'M36 128L52 49H69L86 128 103 207H120L137 128 154 49H171L188 128 205 207H222L239 128 256 49H273L290 128 307 207H324L341 128 358 49H375L407 128'} class="lesson-line"/>
     <path d="M411 51V206M404 58L411 49 418 58M404 198L411 207 418 198" stroke="currentColor" fill="none" stroke-width="2"/>
   </Show>
   <Show when={p.id==='mask'}>
     <path d="M30 208H410M30 208V42" class="lesson-axis"/><text x="32" y="232" class="lesson-plate-note">low</text><text x="365" y="232" class="lesson-plate-note">high</text>
     <path d={b()?'M32 208Q70 201 78 129Q93 62 108 129Q116 197 175 208Z':'M32 208Q115 204 151 73Q179 38 204 100Q230 203 293 208Z'} class="lesson-ink"/>
     <path d={b()?'M197 208Q250 203 280 100Q303 58 329 121Q354 205 410 208Z':'M103 208Q165 203 190 109Q211 51 238 97Q254 197 352 208Z'} class="lesson-accent"/>
   </Show>
   <Show when={p.id==='monitor'}>
     <path d="M45 65L112 62 116 193 43 197Z" class="lesson-ink"/><circle cx="80" cy="146" r="27" fill="var(--lesson-paper)" stroke="currentColor" stroke-width="3"/><circle cx="80" cy="95" r="11" fill="var(--lesson-paper)"/>
     <text x="154" y="228" class="lesson-plate-note">{b()?'quieter':'louder'}</text><For each={[0,1,2,3,4,5,6,7,8]}>{i=><rect x={155+i*25} y={200-(i+1)*15} width="16" height={(i+1)*15} transform={`rotate(-2 ${155+i*25} 200)`} class={i<(b()?4:8)?'lesson-accent':'lesson-dim'}/>}</For>
   </Show>
   <Show when={p.id==='duck'}>
     <path d="M34 90H407M34 196H407" class="lesson-axis"/><text x="27" y="110" class="lesson-plate-note">kick</text><text x="27" y="225" class="lesson-plate-note">{b()?'bass / ducked':'bass / steady'}</text>
     <For each={[53,141,229,317]}>{x=><path d={`M${x} 90q8 -74 16 0h18`} class="lesson-line"/>}</For>
     <path d={b()?'M34 150H53Q60 210 80 168T141 150Q148 210 168 168T229 150Q236 210 256 168T317 150Q324 210 344 168T407 150':'M34 150H407'} class="lesson-line"/>
     <For each={[61,149,237,325]}>{x=><path d={`M${x} 101v35m-5 -6l5 6 5-6`} class="lesson-axis"/>}</For>
   </Show>
   <Show when={p.id==='mono'}>
     <path d="M35 70H406M35 131H406M35 195H406" class="lesson-axis"/><text x="20" y="94" class="lesson-plate-note">l</text><text x="20" y="155" class="lesson-plate-note">r</text><text x="30" y="232" class="lesson-plate-note">{b()?'mono / reinforces':'mono / cancels'}</text>
     <path d="M35 70Q52 30 69 70T103 70T137 70T171 70T205 70T239 70T273 70T307 70T341 70T375 70T409 70" class="lesson-line"/>
     <path d={b()?'M35 131Q52 91 69 131T103 131T137 131T171 131T205 131T239 131T273 131T307 131T341 131T375 131T409 131':'M35 131Q52 171 69 131T103 131T137 131T171 131T205 131T239 131T273 131T307 131T341 131T375 131T409 131'} class="lesson-secondary"/>
     <path d={b()?'M35 195Q52 151 69 195T103 195T137 195T171 195T205 195T239 195T273 195T307 195T341 195T375 195T409 195':'M35 195H409'} class="lesson-line"/>
   </Show>
   <Show when={p.id==='crush'}>
     <path d="M31 130H409" class="lesson-axis"/>
     <path d={b()?'M32 129Q50 71 68 129T104 129L124 60H145V198H181V84H208V174H244V120H278Q296 63 314 129T350 129T386 129T409 129':'M32 129Q50 71 68 129T104 129T140 129T176 129T212 129T248 129T284 129T320 129T356 129T392 129T409 129'} class="lesson-line"/>
     <path d={b()?'M33 224H128L265 236 277 224H409':'M33 224H409'} class="lesson-secondary"/><text x="34" y="211" class="lesson-plate-note">effect sample rate</text>
   </Show>
   <Show when={LESSON_IDS.indexOf(p.id)>=6}><ExtraPlate id={p.id} b={b()}/></Show>
 </svg>;
}

function LessonRoom(p:{close:()=>void}) {
 const [id,setId]=createSignal<LessonId>('gain');
 const [playing,setPlaying]=createSignal<LessonSide|null>(null);
 const [query,setQuery]=createSignal('');
 const normalize=(v:string)=>v.toLowerCase().replace(/[^a-z0-9]+/g,' ').trim();
 const matches=(x:LessonId)=>{const d=issues[x];const q=normalize(query());const terms=normalize([d.name,d.sub,d.body,d.source??'',d.practice??'',genres[x],...chapters.filter(c=>c.ids.includes(x)).map(c=>c.label)].join(' '));return !q||q.split(' ').every(word=>terms.includes(word));};
 const [selected,setSelected]=createSignal<LessonSide|null>(null);
 const [error,setError]=createSignal(false);
 const busy=()=>!!(U.playing||U.patPlaying||S.transport.playing||S.transport.rec||S.transport.monitor);
 let generation=0;
 const player=createLessonPlayer(setPlaying,busy);
 const stop=()=>{generation++;player.stop();};
 const choose=(next:LessonId)=>{stop();setId(next);setSelected(null);setError(false);};
 const audition=async(side:LessonSide)=>{setSelected(side);setError(false);const g=++generation;const ok=await player.play(id(),side);if(g===generation&&!ok&&!busy())setError(true);};
 effect(()=>{if(busy())stop();});
 const onHide=()=>{if(document.hidden)stop();};
 document.addEventListener('visibilitychange',onHide);
 onCleanup(()=>{generation++;document.removeEventListener('visibilitychange',onHide);player.close();});
 return <DialogBoundary name="Production lessons" close={p.close}>
  <div class="overlay lesson-overlay" onPointerDown={p.close}>
   <div class="dialog lesson-room" ref={el=>modal(el,{close:p.close})} aria-labelledby="lesson-heading" data-lesson-room onPointerDown={e=>e.stopPropagation()}>
    <header class="lesson-banner"><div><div class="lesson-edition"><BrandLockup size={18}/><span class="lesson-volume">producer playbook / vol. 01</span></div><h1 id="lesson-heading">learn by ear.</h1></div><button class="lesson-close" title="Close the listening room and stop its audio" aria-label="Close production lessons" onClick={p.close}>×</button></header>
    <div class="lesson-layout">
      <nav class="lesson-index" aria-label="Production lessons"><label class="lesson-search-label" for="lesson-search">find a technique</label><input id="lesson-search" type="search" title="Search techniques, genres, and artist or producer references" value={query()} onInput={e=>setQuery(e.currentTarget.value)} placeholder="808, swing, disclosure…" /><div class="lesson-chapters"><For each={chapters}>{chapter=><Show when={chapter.ids.some(matches)}><h3>{chapter.label}</h3><For each={chapter.ids.filter(matches)}>{x=><button data-lesson-id={x} aria-current={id()===x?'true':undefined} title={`Open lesson ${numberFor(x)}: ${issues[x].name}`} onClick={()=>choose(x)}><span>{numberFor(x)}</span><b>{issues[x].name}<small>{issues[x].sub.split(' / ')[1]}</small></b></button>}</For></Show>}</For><Show when={!LESSON_IDS.some(matches)}><p class="lesson-empty">no matching techniques</p></Show></div></nav>
      <article class="lesson-spread"><div class="lesson-kicker">{numberFor(id())} / {issues[id()].sub.split(' / ')[1]}</div><h2>{issues[id()].name}</h2><p class="lesson-genres">{genres[id()]}</p><p class="lesson-description">{issues[id()].body}</p><ComicPlate id={id()} side={selected()}/>
      <div class="lesson-controls">
        <button data-lesson-a aria-pressed={selected()==='a'?'true':'false'} disabled={busy()} title="Play original synthetic example A at a limited digital level" onClick={()=>void audition('a')}><strong>A</strong><span>{issues[id()].a}</span></button>
        <button data-lesson-b aria-pressed={selected()==='b'?'true':'false'} disabled={busy()} title="Play the changed synthetic example B at a limited digital level" onClick={()=>void audition('b')}><strong>B</strong><span>{issues[id()].b}</span></button>
        <button class="lesson-stop" title="Stop the listening example immediately" disabled={!playing()} onClick={stop}>Stop</button>
      </div>
      <p class="lesson-status" role="status" aria-live="polite">{busy()?'Stop playback or recording to audition.':error()?'Audio could not start. Try again when your audio device is available.':playing()?`Playing example ${playing()!.toUpperCase()} · 3.2 sec`:'Choose A or B to listen.'}</p>
      <aside class="lesson-note">{issues[id()].tip}</aside>
      <Show when={issues[id()].practice}><div class="lesson-practice"><b>try it in the studio</b><p>{issues[id()].practice}</p></div></Show>
      <Show when={issues[id()].source}><p class="lesson-reference"><b>further listening / reading</b><br/>{issues[id()].source}</p></Show>
      </article>
    </div>
    <footer class="lesson-footer">16 original listening studies · optional · start with your output low · no project changes</footer>
   </div>
  </div>
 </DialogBoundary>;
}

export function LessonShelfButton(p:{class?:string}) {
 const [open,setOpen]=createSignal(false);
 return <><button class={p.class} title="Open the optional producer playbook of illustrated before-and-after listening exercises" onClick={()=>setOpen(true)} data-production-lessons>Producer playbook</button>
 <Show when={open()}><Portal mount={document.querySelector('.app')??document.body}><LessonRoom close={()=>setOpen(false)}/></Portal></Show></>;
}
