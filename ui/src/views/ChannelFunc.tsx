// A channel's Functions page (FL Studio's Channel settings ▸ Miscellaneous): what the channel does
// to its notes before they sound, the same for every kind of channel. Scale and Chord come first, as
// they do in the sound (channels whose keys pick sounds have neither). Cards with a switch and a
// picture of what happens to the notes — the slide between two notes, the arpeggio's order, the echo's
// repeats fading, the swung off-beats — the key range as a keyboard to drag, and quick setups on top.
// A sampler adds its cut group.
import { skin } from '../lib/color';
import { createMemo, For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { chanFuncDefault, RATES, type ChanFunc, type Channel, type ChordFx, type ScaleFx } from '../api/types';
import { clamp } from '../lib/format';
import { t, type TranslationKey } from '../lib/i18n';
import { CHORD_NOTES_MAX, CHORD_PRESETS, CHORD_SEMI_MAX, chordFx, chordFxDefault, chordPresetOf, freeSemi, keysPickSounds, presetChord, scaleFxDefault, snapKey, usedNotes } from '../lib/noteFx';
import { slideOn, slides } from '../lib/slideBass';
import { SCALES } from '../lib/pattern';
import { NOTE_NAMES, noteName } from '../lib/pitch';
import { commit, Gesture, wheelEdit } from '../state/edit';
import { chanOp, curPat } from '../state/pattern';
import { keyName, songKey } from '../state/songKey';
import { say } from '../state/ui';
import { track } from '../ui/drag';
import { Knob } from '../ui/Knob';

/** The channel's functions, with the defaults filled in. */
export const funcOf = (c: Channel): Required<ChanFunc> => {
  const d = { ...chanFuncDefault(), stinScale: scaleFxDefault(), stinChord: chordFxDefault() }, f = c.func;
  return f ? { ...d, ...f, arp: { ...d.arp, ...f.arp }, echo: { ...d.echo, ...f.echo }, stinScale: { ...d.stinScale, ...f.stinScale }, stinChord: f.stinChord ? chordFx(f.stinChord.on, usedNotes(f.stinChord)) : d.stinChord } : d;
};
/** Whether any function changes how the channel's notes play (the tab's light). */
export function funcActive(c: Channel): boolean {
  const f = funcOf(c);
  return f.keyLo > 0 || f.keyHi < 127 || f.mono || f.arp.mode > 0 || f.echo.on || f.swing > 0 || ((f.stinScale.on || f.stinChord.on) && !keysPickSounds(c));
}
/** The key range for the keyboard, when the channel does not play every key. */
export const funcRange = (c: Channel): readonly [number, number] | undefined => {
  const f = funcOf(c);
  return f.keyLo > 0 || f.keyHi < 127 ? [f.keyLo, f.keyHi] : undefined;
};

const ARP: { mode: number; label: TranslationKey; path: string }[] = [
  { mode: 1, label: 'b.fn.arpUp', path: 'M3 14 8 9l5-5' },
  { mode: 2, label: 'b.fn.arpDown', path: 'M3 4l5 5 5 5' },
  { mode: 3, label: 'b.fn.arpUpDown', path: 'M2 13l4-8 4 8 4-8' },
  { mode: 4, label: 'b.fn.arpRandom', path: 'M3 11l3-6 3 9 3-7 2 4' },
];
const isBlack = (k: number) => [1, 3, 6, 8, 10].includes(k % 12);

export function FunctionsPage(props: { channel: () => Channel; cut?: JSX.Element }) {
  const c = props.channel;
  const f = () => funcOf(c());
  const glides = () => c().kind !== 'plugin';
  const op = (patch: Partial<ChanFunc>) => chanOp(c(), { func: { ...f(), ...patch } });
  const set = (patch: Partial<ChanFunc>, label: TranslationKey, heard?: string) => {
    commit([op(patch)], t(label));
    if (heard) say(c().name + ' · ' + heard);
  };
  /** A header-size knob over a function's value: one undo step per drag. */
  const knob = (o: { key: string; label: TranslationKey; position: () => number; text: () => string; patch: (v: number) => Partial<ChanFunc>; def: number; title?: TranslationKey; color?: string }) => {
    let g: Gesture | null = null;
    return <Knob key={'fn' + o.key + c().id} size="hd" color={skin(o.color)} label={t(o.label)} title={o.title ? t(o.title) : undefined} t={o.position} text={o.text}
      onStart={() => { g = new Gesture(t(o.label)); }}
      onChange={v => { g?.update([op(o.patch(v))]); say(c().name + ' · ' + t(o.label) + ' ' + o.text()); }}
      onEnd={() => { g?.end(); g = null; }}
      onReset={() => commit([op(o.patch(o.def))], t(o.label))}
      onWheel={v => wheelEdit('fn' + o.key + c().id, t(o.label), [op(o.patch(v))])} />;
  };
  const rateKnob = (key: string, label: TranslationKey, get: () => number, patch: (i: number) => Partial<ChanFunc>, def: number) =>
    knob({ key, label, position: () => get() / (RATES.length - 1), text: () => RATES[get()].label, patch: v => patch(Math.round(clamp(v, 0, 1) * (RATES.length - 1))), def: def / (RATES.length - 1) });
  const power = (on: () => boolean, toggle: () => void, label: TranslationKey) => (
    <button title={t('u.switchPart')} class={['fnpw', { on: on() }]} role="switch" aria-checked={on() ? 'true' : 'false'} aria-label={t(label)} onClick={toggle} />
  );

  const QUICK: { id: string; label: TranslationKey; tip: TranslationKey; patch: () => Partial<ChanFunc>; on: () => boolean }[] = [
    { id: 'slide', label: 'b.fq.slide', tip: glides() ? 'b.fq.slideTip' : 'b.fq.monoTip', patch: () => (glides() ? slideOn(f()) : { mono: true }), on: () => (glides() ? slides(c()) : f().mono) },
    { id: 'arp', label: 'b.fq.arp', tip: 'b.fq.arpTip', patch: () => ({ arp: { mode: 1, rate: 6, range: 1, gate: 0.5 } }), on: () => f().arp.mode === 1 && f().arp.rate === 6 },
    { id: 'echo', label: 'b.fq.echo', tip: 'b.fq.echoTip', patch: () => ({ echo: { on: true, times: 3, rate: 5, fade: 0.5 } }), on: () => f().echo.on },
    { id: 'shuffle', label: 'b.fq.shuffle', tip: 'b.fq.shuffleTip', patch: () => ({ swing: 0.55 }), on: () => f().swing > 0 },
  ];
  const quickOff = (id: string): Partial<ChanFunc> => {
    const d = chanFuncDefault();
    return id === 'slide' ? { mono: false, glide: d.glide } : id === 'arp' ? { arp: d.arp } : id === 'echo' ? { echo: { ...f().echo, on: false } } : { swing: 0 };
  };

  // Scale and Chord
  const sc = () => f().stinScale, ch = () => f().stinChord;
  const setScale = (p: Partial<ScaleFx>, heard?: string) => set({ stinScale: { ...sc(), ...p } }, 'b.fn.scale', heard);
  const setChord = (c: ChordFx, heard?: string) => set({ stinChord: c }, 'b.fn.chord', heard);
  /** The key Scale puts notes in, or null while it follows a song without one (the engine then moves nothing). */
  const scaleKey = () => {
    if (!sc().follow) return { root: sc().key, scale: sc().scale };
    const k = songKey();
    return k.from === 'set' ? k : null;
  };
  const SNAPS: { mode: ScaleFx['mode']; label: TranslationKey }[] = [
    { mode: 'nearest', label: 'b.fn.scNearest' }, { mode: 'up', label: 'b.fn.scUp' }, { mode: 'down', label: 'b.fn.scDown' },
  ];
  const withNote = (i: number, p: { semi?: number; vel?: number }) => ({ stinChord: { ...ch(), notes: ch().notes.map((x, k) => (k === i ? { ...x, ...p } : x)) } });
  const semiText = (s: number) => (s > 0 ? '+' : '') + s;
  const addNote = () => {
    const u = usedNotes(ch()), top = Math.max(0, ...u.map(x => x.semi)), at = u.length;
    const semi = freeSemi(ch(), at, Math.min(CHORD_SEMI_MAX, top + 3));
    setChord(chordFx(ch().on, [...u, { semi, vel: 0.8 }]), semiText(semi));
  };

  return (
    <div class="fnpage">
      <div class="shquick">
        <span class="shql">{t('b.q.title')}</span>
        <For each={QUICK}>{q => (
          <button class={['shq', { on: q.on() }]} title={t(q.tip)} aria-pressed={q.on() ? 'true' : 'false'}
            onClick={() => set(q.on() ? quickOff(q.id) : q.patch(), q.label, q.on() ? t('b.fn.off') : t(q.label))}>{t(q.label)}</button>
        )}</For>
      </div>

      <div class="fncard full">
        <div class="fnct">{t('b.fn.keys')} <span class="fnsubt">{f().keyLo > 0 || f().keyHi < 127 ? noteName(f().keyLo) + ' – ' + noteName(f().keyHi) : t('b.fn.allKeysHint')}</span>
          <Show when={f().keyLo > 0 || f().keyHi < 127}>
            <button title={t('u.allKeys')} class="smallbtn fnall" onClick={() => set({ keyLo: 0, keyHi: 127 }, 'b.fn.keys', t('b.fn.allKeys'))}>{t('b.fn.allKeys')}</button>
          </Show>
        </div>
        <KeyRange lo={() => f().keyLo} hi={() => f().keyHi} commit={(lo, hi, g) => g.update([op({ keyLo: lo, keyHi: hi })])} />
      </div>

      <Show when={!keysPickSounds(c())} fallback={<span class="fnhint" data-fn-pads>{t('b.fn.padsHint')}</span>}>
        <div class="fncards">
          <div class={['fncard', { off: !sc().on }]} data-fn="scale">
            <div class="fnct">{t('b.fn.scale')}{power(() => sc().on, () => setScale({ on: !sc().on }, t(sc().on ? 'b.fn.off' : 'b.fn.on')), 'b.fn.scale')}</div>
            <div class="fnbody">
              <div class="fnpick" role="radiogroup" aria-label={t('b.fn.scWhich')}>
                <button title={t('u.scaleFollow')} role="radio" aria-checked={sc().follow ? 'true' : 'false'} class={{ on: sc().follow }} onClick={() => setScale({ follow: true }, t('b.fn.scSong'))}>{t('b.fn.scSong')}</button>
                <button title={t('u.scaleFollow')} role="radio" aria-checked={sc().follow ? 'false' : 'true'} class={{ on: !sc().follow }}
                  onClick={() => { const k = scaleKey(); setScale({ follow: false, ...(k && sc().follow ? { key: k.root, scale: k.scale } : {}) }, t('b.fn.scOwn')); }}>{t('b.fn.scOwn')}</button>
              </div>
              <Show when={!sc().follow} fallback={<span class="fnhint">{songKey().from === 'set' ? t('b.fn.scFollows', { key: keyName(songKey()) }) : t('b.fn.scNoKey')}</span>}>
                <div class="fnsels">
                  <select title={t('u.scalePick')} class="sel" aria-label={t('b.fn.scKey')} value={String(sc().key)} onChange={e => setScale({ key: +e.currentTarget.value })}>
                    <For each={NOTE_NAMES}>{(n, i) => <option value={String(i())}>{n}</option>}</For>
                  </select>
                  <select title={t('u.scalePick')} class="sel" aria-label={t('b.fn.scale')} value={String(sc().scale)} onChange={e => setScale({ scale: +e.currentTarget.value })}>
                    <For each={SCALES}>{s => <option value={String(s[1])}>{t(s[0])}</option>}</For>
                  </select>
                </div>
              </Show>
              <ScalePic at={k => { const s = scaleKey(); return s ? snapKey(s.root, s.scale, sc().mode, k) : k; }} />
              <div class="fnpick" role="radiogroup" aria-label={t('b.fn.scMove')} title={t('b.fn.scMoveTip')}>
                <For each={SNAPS}>{m => (
                  <button role="radio" aria-checked={sc().mode === m.mode ? 'true' : 'false'} class={{ on: sc().mode === m.mode }} onClick={() => setScale({ mode: m.mode }, t(m.label))}>{t(m.label)}</button>
                )}</For>
              </div>
            </div>
          </div>

          <div class={['fncard', { off: !ch().on }]} data-fn="chord">
            <div class="fnct">{t('b.fn.chord')}{power(() => ch().on, () => setChord({ ...ch(), on: !ch().on }, t(ch().on ? 'b.fn.off' : 'b.fn.on')), 'b.fn.chord')}</div>
            <div class="fnbody">
              <div class="fnpick wrap" role="radiogroup" aria-label={t('b.fn.chPreset')}>
                <For each={CHORD_PRESETS}>{p => {
                  const on = () => chordPresetOf(ch()) === p.id;
                  return <button title={t('u.chordKey')} role="radio" aria-checked={on() ? 'true' : 'false'} class={{ on: on() }} onClick={() => setChord(presetChord(p.id), t(p.label))}>{t(p.label)}</button>;
                }}</For>
              </div>
              <ChordPic chord={ch} />
              <div class="fnchnotes">
                <For each={Array.from({ length: CHORD_NOTES_MAX }, (_, i) => i)}>{i => (
                  <Show when={i < ch().n}>
                    <div class="fnchnote" data-chord-note={i}>
                      {knob({ key: 'cs' + i, label: 'b.fn.chNote', title: 'b.fn.chNoteTip', position: () => (ch().notes[i].semi + CHORD_SEMI_MAX) / (2 * CHORD_SEMI_MAX), text: () => semiText(ch().notes[i].semi),
                        patch: v => withNote(i, { semi: freeSemi(ch(), i, Math.round(clamp(v, 0, 1) * 2 * CHORD_SEMI_MAX) - CHORD_SEMI_MAX) }), def: (12 + CHORD_SEMI_MAX) / (2 * CHORD_SEMI_MAX) })}
                      {knob({ key: 'cv' + i, label: 'b.fn.chLoud', title: 'b.fn.chLoudTip', position: () => ch().notes[i].vel, text: () => Math.round(ch().notes[i].vel * 100) + ' %',
                        patch: v => withNote(i, { vel: Math.round(clamp(v, 0, 1) * 100) / 100 }), def: 0.8 })}
                      <button class="smallbtn" aria-label={t('b.fn.chRemove')} title={t('b.fn.chRemove')}
                        onClick={() => setChord(chordFx(ch().on, usedNotes(ch()).filter((_, k) => k !== i)), t('b.fn.chRemove'))}>×</button>
                    </div>
                  </Show>
                )}</For>
                <Show when={ch().n < CHORD_NOTES_MAX}><button title={t('u.chordAddNote')} class="smallbtn" data-chord-add onClick={addNote}>{t('b.fn.chAdd')}</button></Show>
              </div>
            </div>
          </div>
        </div>
      </Show>

      <div class="fncards">
        <div class={['fncard', { off: !f().mono }]}>
          <div class="fnct">{t('b.fn.monoCard')}{power(() => f().mono, () => set({ mono: !f().mono }, 'b.fn.notes', t(f().mono ? 'b.fn.poly' : 'b.fn.mono')), 'b.fn.monoCard')}</div>
          <div class="fnbody">
            <SlidePic glide={() => (glides() ? f().glide : 0)} />
            <Show when={glides()} fallback={<span class="fnhint">{t('b.fn.noGlidePlugin')}</span>}>
              {knob({ key: 'glide', label: 'b.fn.glide', title: 'b.fn.glideTip', position: () => Math.sqrt(f().glide / 2000), text: () => Math.round(f().glide) + ' ms',
                patch: v => ({ glide: Math.round(clamp(v, 0, 1) ** 2 * 2000) }), def: 0 })}
            </Show>
          </div>
        </div>

        <div class={['fncard', { off: !f().arp.mode }]}>
          <div class="fnct">{t('b.fn.arp')}{power(() => f().arp.mode > 0, () => set({ arp: { ...f().arp, mode: f().arp.mode ? 0 : 1 } }, 'b.fn.arp', t(f().arp.mode ? 'b.fn.off' : 'b.fn.on')), 'b.fn.arp')}</div>
          <div class="fnbody">
            <div class="fnpick" role="radiogroup" aria-label={t('b.fn.arp')}>
              <For each={ARP}>{a => (
                <button role="radio" aria-checked={f().arp.mode === a.mode ? 'true' : 'false'} class={{ on: f().arp.mode === a.mode }} title={t(a.label)} aria-label={t(a.label)}
                  onClick={() => set({ arp: { ...f().arp, mode: a.mode } }, 'b.fn.arp', t(a.label))}>
                  <svg width="18" height="16" viewBox="0 0 16 16" aria-hidden="true"><path d={a.path} fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>
                </button>
              )}</For>
            </div>
            <ArpPic arp={() => f().arp} />
            <div class="fnknobs">
              {rateKnob('arate', 'b.fn.speed', () => f().arp.rate, i => ({ arp: { ...f().arp, rate: i } }), 6)}
              {knob({ key: 'arng', label: 'b.fn.octaves', position: () => (f().arp.range - 1) / 3, text: () => String(f().arp.range), patch: v => ({ arp: { ...f().arp, range: 1 + Math.round(clamp(v, 0, 1) * 3) } }), def: 0 })}
              {knob({ key: 'gate', label: 'b.fn.gate', position: () => (f().arp.gate - 0.05) / 0.95, text: () => Math.round(f().arp.gate * 100) + ' %',
                patch: v => ({ arp: { ...f().arp, gate: Math.round((0.05 + clamp(v, 0, 1) * 0.95) * 100) / 100 } }), def: (0.5 - 0.05) / 0.95 })}
            </div>
          </div>
        </div>

        <div class={['fncard', { off: !f().echo.on }]}>
          <div class="fnct">{t('b.fn.echoCard')}{power(() => f().echo.on, () => set({ echo: { ...f().echo, on: !f().echo.on } }, 'b.fn.echo', t(f().echo.on ? 'b.fn.off' : 'b.fn.on')), 'b.fn.echoCard')}</div>
          <div class="fnbody">
            <EchoPic echo={() => f().echo} />
            <div class="fnknobs">
              {knob({ key: 'etimes', label: 'b.fn.times', position: () => (f().echo.times - 1) / 7, text: () => String(f().echo.times), patch: v => ({ echo: { ...f().echo, times: 1 + Math.round(clamp(v, 0, 1) * 7) } }), def: 2 / 7 })}
              {rateKnob('erate', 'b.fn.every', () => f().echo.rate, i => ({ echo: { ...f().echo, rate: i } }), 5)}
              {knob({ key: 'efade', label: 'b.fn.fade', title: 'b.fn.fadeTip', position: () => f().echo.fade, text: () => Math.round(f().echo.fade * 100) + ' %',
                patch: v => ({ echo: { ...f().echo, fade: Math.round(clamp(v, 0, 1) * 100) / 100 } }), def: 0.5 })}
            </div>
          </div>
        </div>

        <div class="fncard">
          <div class="fnct">{t('b.fn.swing')}</div>
          <div class="fnbody">
            <SwingPic swing={() => f().swing} />
            {knob({ key: 'swing', label: 'b.fn.amount', title: 'b.fn.swingTip', color: 'var(--amber)', position: () => f().swing, text: () => Math.round(f().swing * 100) + ' %',
              patch: v => ({ swing: Math.round(clamp(v, 0, 1) * 100) / 100 }), def: 0 })}
            <Show when={curPat()?.stinFeel?.groove}><span class="fnhint">{t('b.gv.swingOff')}</span></Show>
          </div>
        </div>
      </div>

      <Show when={props.cut}>
        <div class="fncard full fncut">
          <div class="fnct">{t('b.fn.cutCard')}</div>
          <span class="fnhint">{t('b.fn.cutHint')}</span>
          {props.cut}
        </div>
      </Show>
    </div>
  );
}

/** The key range: a keyboard with a bar over the keys it plays; drag its ends. */
function KeyRange(props: { lo: () => number; hi: () => number; commit: (lo: number, hi: number, g: Gesture) => void }) {
  let keys!: HTMLDivElement;
  const LO = 12, HI = 120;
  const whites = Array.from({ length: HI - LO + 1 }, (_, i) => LO + i).filter(k => !isBlack(k));
  const pos = (k: number) => { const i = whites.findIndex(w => w >= clamp(k, LO, HI)); return (i < 0 ? whites.length : i) / whites.length; };
  const end = (k: number) => { const i = whites.findIndex(w => w > clamp(k, LO, HI)); return (i < 0 ? whites.length : i) / whites.length; };
  // the black keys, each over the gap after its white one, as on the windows' keyboards
  const blacks = whites.flatMap((k, i) => (k + 1 <= HI && isBlack(k + 1) ? [{ key: k + 1, at: (i + 1) / whites.length }] : []));
  const down = (e: PointerEvent, which: 'lo' | 'hi') => {
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    const r = keys.getBoundingClientRect(), g = new Gesture(t('b.fn.keys'));
    track(ev => {
      const u = clamp((ev.clientX - r.left) / r.width, 0, 0.9999), k = whites[Math.floor(u * whites.length)];
      // the ends of the travel mean "every key"
      const lo = which === 'lo' ? (u < 0.01 ? 0 : Math.min(k, props.hi())) : props.lo();
      const hi = which === 'hi' ? (u > 0.99 ? 127 : Math.max(k, props.lo())) : props.hi();
      props.commit(lo, hi, g);
      say(noteName(lo) + ' – ' + noteName(hi));
    }, () => g.end(), 'ew-resize');
  };
  return (
    <div class="fnrange">
      <div class="fnsel" style={{ left: (props.lo() <= LO ? 0 : pos(props.lo())) * 100 + '%', right: (1 - (props.hi() >= HI ? 1 : end(props.hi()))) * 100 + '%' }}>
        <span onPointerDown={e => down(e, 'lo')} title={t('b.fn.from')} />
        <span onPointerDown={e => down(e, 'hi')} title={t('b.fn.to')} />
      </div>
      <div ref={keys} class="fnkeys">
        <For each={whites}>{k => <i class={{ out: k < props.lo() || k > props.hi(), c: k % 12 === 0 }} data-n={k % 12 === 0 ? noteName(k) : undefined} />}</For>
        <For each={blacks}>{b => <b class={{ out: b.key < props.lo() || b.key > props.hi() }} style={{ left: b.at * 100 + '%', width: 62 / whites.length + '%' }} />}</For>
      </div>
    </div>
  );
}

const W = 240, H = 46;
/** An octave of keys (below) and where the scale puts each (above). */
function ScalePic(props: { at: (key: number) => number }) {
  const x = (k: number) => 14 + (k - 60) * 18;
  return <svg class="fnviz" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
    <For each={Array.from({ length: 12 }, (_, i) => 60 + i)}>{k => <>
      <line x1={x(k)} y1="36" x2={x(props.at(k))} y2="12" class={props.at(k) === k ? 'fnsep' : 'fnmove'} />
      <rect x={x(k) - 4} y="34" width="8" height="5" rx="1" class="fnon" />
      <rect x={x(props.at(k)) - 5} y="8" width="10" height="6" rx="1.5" class="fnn" />
    </>}</For>
  </svg>;
}
/** The played note, then the chord it plays, each note as bright as it is loud. */
function ChordPic(props: { chord: () => ChordFx }) {
  const notes = createMemo(() => {
    const u = [{ semi: 0, vel: 1 }, ...usedNotes(props.chord())], lo = Math.min(...u.map(x => x.semi)), hi = Math.max(lo + 12, ...u.map(x => x.semi));
    return u.map(x => ({ y: 40 - (x.semi - lo) / (hi - lo) * 34, v: x.vel }));
  });
  return <svg class="fnviz" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
    <rect x="8" y={notes()[0].y - 2} width="60" height="4" rx="1" class="fnchord" />
    <line x1="80" x2="80" y1="4" y2="42" class="fnsep" />
    <For each={notes()}>{n => <rect x="92" y={n.y - 2} width="140" height="4" rx="1" class="fnn" opacity={0.25 + 0.75 * n.v} />}</For>
  </svg>;
}
/** Two notes, the second sliding in from the first's pitch over the glide. */
function SlidePic(props: { glide: () => number }) {
  const g = () => Math.min(90, props.glide() / 2000 * 220);
  return <svg class="fnviz" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
    <rect x="10" y="30" width="90" height="7" rx="2" class="fnn" />
    <path d={`M100 33.5C${100 + g() * 0.5} 33.5 ${100 + g() * 0.5} 12.5 ${100 + g()} 12.5H228`} fill="none" class="fnslide" />
  </svg>;
}
/** A chord on the left, the arpeggio's steps after it. */
function ArpPic(props: { arp: () => ChanFunc['arp'] }) {
  const steps = createMemo(() => {
    const a = props.arp(), chord = [0, 4, 7], up: number[] = [];
    for (let o = 0; o < a.range; o++) for (const n of chord) up.push(n + o * 12);
    const seq = a.mode === 2 ? [...up].reverse() : a.mode === 3 ? [...up, ...up.slice(1, -1).reverse()] : a.mode === 4 ? [3, 0, 5, 1, 4, 2, 0, 3].map(i => up[i % up.length]) : up;
    const top = Math.max(...up), y = (n: number) => 40 - n / (top || 1) * 32, sw = Math.max(6, RATES[a.rate].beats * 36);
    const out: { x: number; y: number; w: number }[] = [];
    for (let i = 0, x = 42; x < W - 4; i++, x += sw) out.push({ x, y: y(seq[i % seq.length]), w: Math.max(2, sw * a.gate - 1) });
    return { chord: chord.map(y), out };
  });
  return <svg class="fnviz" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
    <For each={steps().chord}>{y => <rect x="4" y={y - 2} width="26" height="4" rx="1" class="fnchord" />}</For>
    <line x1="36" x2="36" y1="4" y2="42" class="fnsep" />
    <For each={steps().out}>{s => <rect x={s.x} y={s.y - 2} width={s.w} height="4" rx="1" class="fnn" />}</For>
  </svg>;
}
/** The note, then its repeats, each quieter. */
function EchoPic(props: { echo: () => ChanFunc['echo'] }) {
  const reps = createMemo(() => {
    const e = props.echo(), ew = Math.max(8, RATES[e.rate].beats * 90), nw = Math.max(4, ew - 6), out: { x: number; v: number; w: number }[] = [];
    let v = 1;
    for (let i = 1; i <= e.times; i++) { v *= e.fade; out.push({ x: 8 + i * ew, v, w: nw }); }
    return { nw, out };
  });
  return <svg class="fnviz" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
    <rect x="8" y="16" width={reps().nw} height="14" rx="2" class="fnn" />
    <For each={reps().out}>{r => <rect x={r.x} y={23 - 7 * r.v} width={r.w} height={Math.max(1.5, 14 * r.v)} rx="2" class="fnn" opacity={0.25 + 0.75 * r.v} />}</For>
  </svg>;
}
/** Sixteen 16ths, the off-beats pushed late by the swing. */
function SwingPic(props: { swing: () => number }) {
  return <svg class="fnviz" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
    <For each={Array.from({ length: 16 }, (_, i) => i)}>{i => (
      <rect x={6 + i * 14.5 + (i % 2 ? props.swing() * 7 : 0)} y={i % 4 ? 20 : 12} width="5" height={i % 4 ? 14 : 22} rx="1" class={i % 2 ? 'fnoff' : 'fnon'} />
    )}</For>
  </svg>;
}
