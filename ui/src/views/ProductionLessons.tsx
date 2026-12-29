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

const issues: Record<LessonId,{name:string;sub:string;body:string;a:string;b:string;tip:string;diagram:string}> = {
 gain:{name:'leave room',sub:'01 / gain staging',body:'Balance the faders before adding effects. Keep the input to each processor below its overload point; faders alone cannot undo distortion that already happened.',a:'overloaded input',b:'clean input',tip:'Hear the rough peaks become clean. These two examples are level-matched, so louder is not the answer.',diagram:'Waveform exceeds the clipping ceiling, then fits below it.'},
 mask:{name:'make space',sub:'02 / frequency masking',body:'Sounds with overlapping frequencies can hide one another. Choose a complementary sound, octave or voicing first; use EQ only if the arrangement still clashes.',a:'crowded register',b:'separated register',tip:'Listen for the second tone emerging, instead of turning everything up.',diagram:'Two overlapping frequency bands separate into distinct spaces.'},
 monitor:{name:'turn it down',sub:'03 / monitoring',body:'Mix at a comfortable conversational listening level; check briefly at other levels. Loudness can flatter a mix and fatigue your ears. The quieter sample is not necessarily a better mix.',a:'higher demo level',b:'lower demo level',tip:'Keep your physical output comfortable. The examples are deliberately limited; adjust your monitor knob yourself.',diagram:'Two speaker meters show different listening levels.'},
 duck:{name:'give the kick room',sub:'04 / sidechain',body:'A sidechain uses one signal to control another. Here the kick briefly ducks the sustained bass so its attack has space. Adjust amount and release to fit the groove.',a:'kick and bass overlap',b:'kick ducks bass',tip:'Hear the bass recover after each kick. Ducking is a creative choice, not a requirement for every mix.',diagram:'Kick pulses trigger gain dips in the bass envelope.'},
 mono:{name:'check both sides',sub:'05 / mono compatibility',body:'Sum left and right to mono. Opposite-polarity or time-shifted layers can partially cancel. Investigate the source, timing and stereo processing; a polarity flip is not a universal fix.',a:'cancellation in mono',b:'aligned in mono',tip:'Both examples are mono sums. The quiet common tone stays; the cancelled layer returns in B.',diagram:'Opposite-polarity waves cancel; aligned waves reinforce.'},
 crush:{name:'break the signal',sub:'06 / sample-rate automation',body:'Sample-and-hold reduction keeps a signal value for longer, producing intentional aliasing and texture. Sweep the rate downward near a transition, then restore full resolution for contrast.',a:'full resolution',b:'rate falls and resets',tip:'This changes the effect rate, not the song sample rate, bit depth or pitch. Try Patina’s Digital / Sample rate or Contour’s crush-rate lane.',diagram:'A smooth signal turns into coarse steps before returning to full resolution.'},
};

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
 </svg>;
}

function LessonRoom(p:{close:()=>void}) {
 const [id,setId]=createSignal<LessonId>('gain');
 const [playing,setPlaying]=createSignal<LessonSide|null>(null);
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
    <header class="lesson-banner"><div><div class="lesson-edition"><BrandLockup size={18}/><span class="lesson-volume">field notes / vol. 01</span></div><h1 id="lesson-heading">learn by ear.</h1></div><button class="lesson-close" title="Close the listening room and stop its audio" aria-label="Close production lessons" onClick={p.close}>×</button></header>
    <div class="lesson-layout">
      <nav class="lesson-index" aria-label="Production lessons"><For each={LESSON_IDS}>{(x,i)=><button data-lesson-id={x} aria-current={id()===x?'true':undefined} title={`Open lesson ${i()+1}: ${issues[x].name}`} onClick={()=>choose(x)}><span>{String(i()+1).padStart(2,'0')}</span><b>{issues[x].name}</b></button>}</For></nav>
      <article class="lesson-spread"><div class="lesson-kicker">{issues[id()].sub}</div><h2>{issues[id()].name}</h2><p class="lesson-description">{issues[id()].body}</p><ComicPlate id={id()} side={selected()}/>
      <div class="lesson-controls">
        <button data-lesson-a aria-pressed={selected()==='a'?'true':'false'} disabled={busy()} title="Play original synthetic example A at a limited digital level" onClick={()=>void audition('a')}><strong>A</strong><span>{issues[id()].a}</span></button>
        <button data-lesson-b aria-pressed={selected()==='b'?'true':'false'} disabled={busy()} title="Play the changed synthetic example B at a limited digital level" onClick={()=>void audition('b')}><strong>B</strong><span>{issues[id()].b}</span></button>
        <button class="lesson-stop" title="Stop the listening example immediately" disabled={!playing()} onClick={stop}>Stop</button>
      </div>
      <p class="lesson-status" role="status" aria-live="polite">{busy()?'Stop playback or recording to audition.':error()?'Audio could not start. Try again when your audio device is available.':playing()?`Playing example ${playing()!.toUpperCase()} · 3.2 sec`:'Choose A or B to listen.'}</p>
      <aside class="lesson-note">{issues[id()].tip}</aside>
      </article>
    </div>
    <footer class="lesson-footer">Original synthetic exercises · start with your output low · no project changes</footer>
   </div>
  </div>
 </DialogBoundary>;
}

export function LessonShelfButton(p:{class?:string}) {
 const [open,setOpen]=createSignal(false);
 return <><button class={p.class} title="Open interactive production lessons with before-and-after listening exercises" onClick={()=>setOpen(true)} data-production-lessons>Production lessons</button>
 <Show when={open()}><Portal mount={document.querySelector('.app')??document.body}><LessonRoom close={()=>setOpen(false)}/></Portal></Show></>;
}
