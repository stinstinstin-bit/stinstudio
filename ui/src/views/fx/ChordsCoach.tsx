import { DemoMessage } from '../../ui/DownloadSynkopa';
// The Chords effect's window: the chord sounding now and the one coming next, each with how to play it on piano
// (the engine's voicing: root in the left hand, the chord close together in the right, moving as little as possible
// from the chord before) and guitar (a found shape, optionally with a capo), a countdown to the change, and a strip of
// the chords around the playhead. With a capo, Names can name every chord by the shape fingered above it (a sounding
// Cm with a capo on 3 reads Am), the sounding name kept beside it. The chords are everything the effect's insert
// plays (`chordsInsert`): read again when the project changes; the playhead is read every frame and only a change of chord or of the countdown's whole
// beat re-renders anything.
import { createMemo, For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { createSignal, effect, onCleanup } from '../../lib/reactive';
import { be } from '../../api/backend';
import type { CoachChord, Fx, InsertChords } from '../../api/types';
import { chordAt, nextChord, upcoming } from '../../lib/chordCoach';
import { guitarShape, isBlackKey, pianoRange, shapeName, shapeText, type GuitarShape } from '../../lib/chordShapes';
import { fmtBytes } from '../../lib/format';
import { t } from '../../lib/i18n';
import { chordName } from '../../lib/chords';
import { CHORDS, installChordModel, refreshChordModel } from '../../state/chords';
import { findFx, insName, S } from '../../state/store';
import { autoDisplay } from '../../state/automation';
import { curBeat } from '../../state/telemetry';
import { addFrameTask } from '../../ui/frameLoop';

/** Strip: pixels per beat, and beats shown before the playhead. */
const PXB = 14, LEAD = 4;

export function ChordsCoach(props: { fx: Fx; controls: JSX.Element }) {
  const [res, setRes] = createSignal<InsertChords | null>(null);
  const [loading, setLoading] = createSignal(false);
  const [err, setErr] = createSignal<string | null>(null);
  const [installed, setInstalled] = createSignal(0);
  refreshChordModel();
  // the values the controls show: automated ones follow the playhead like the engine plays them
  const param = (id: string) => autoDisplay({ kind: 'fx', fxId: props.fx.id, param: id }) ?? props.fx.params[id] ?? 0;
  const detail = createMemo(() => (param('detail') >= 0.5 ? 1 : 0));
  const capo = createMemo(() => Math.max(0, Math.min(7, Math.round(param('capo')))));
  /** Name the chords as the shapes fingered above the capo (only with a capo). */
  const shapes = createMemo(() => capo() > 0 && param('names') >= 0.5);
  const insert = () => findFx(props.fx.id)?.m;

  // read again on every project change (cheap after an audio source's first analysis), a little after the last one
  // (`have` is not a signal: the reply must not schedule the next request)
  let req = 0, have = false, timer: ReturnType<typeof setTimeout> | undefined;
  effect(() => {
    void S.revision; void installed();
    const id = ++req, fxId = props.fx.id, d = detail() ? 'simple' : 'full';
    clearTimeout(timer);
    timer = setTimeout(() => {
      setLoading(true);
      be().chordsInsert(fxId, d)
        .then(r => { if (id === req) { have = true; setRes(r); setErr(null); } })
        .catch(e => { if (id === req) setErr(String((e as Error)?.message ?? e)); })
        .finally(() => { if (id === req) setLoading(false); });
    }, have ? 150 : 0);
  });
  onCleanup(() => { clearTimeout(timer); req++; });

  const chords = () => res()?.chords ?? [];
  const [cur, setCur] = createSignal(-1);
  const [nxt, setNxt] = createSignal(-1);
  const [left, setLeft] = createSignal(0);
  let bar: HTMLDivElement | undefined, lane: HTMLDivElement | undefined;
  const stop = addFrameTask(() => {
    const cs = chords(), beat = curBeat();
    // inside the song loop the next chord is the one the playhead wraps to, not the one past its end
    const loop = S.project.loop;
    const c = chordAt(cs, beat), up = upcoming(cs, beat, loop), n = up.index;
    if (c !== cur()) setCur(c);
    if (n !== nxt()) setNxt(n);
    const l = n >= 0 ? Math.ceil(up.inBeats - 1e-6) : 0;
    if (l !== left()) setLeft(l);
    if (bar) {
      // through the sounding chord (cut at the loop's end); in a gap, from the chord before
      // (or the start) to the next one
      const ahead = nextChord(cs, beat);
      const loopEnd = loop && loop.b > loop.a && beat >= loop.a && beat < loop.b ? loop.b : Infinity;
      const from = c >= 0 ? cs[c].start : ahead > 0 ? cs[ahead - 1].end : 0;
      const to = Math.min(loopEnd, c >= 0 ? cs[c].end : ahead >= 0 ? cs[ahead].start : from);
      bar.style.width = to > from ? `${Math.max(0, Math.min(1, (beat - from) / (to - from))) * 100}%` : '0%';
    }
    if (lane) lane.style.transform = `translateX(${(LEAD - beat) * PXB}px)`;
  });
  onCleanup(stop);

  const now = () => chords()[cur()] ?? null;
  const next = () => chords()[nxt()] ?? null;
  const flats = () => res()?.flats ?? false;
  /** What a chord is called here: as it sounds, or as the shape fingered above the capo. */
  const label = (c: CoachChord) => (shapes() ? shapeName(c.root, c.quality, capo(), flats()) : c.name);
  const source = () => {
    const cs = chords(), a = cs.some(c => c.from === 'audio'), n = cs.some(c => c.from === 'notes');
    return a && n ? t('c.coach.fromBoth') : a ? t('c.coach.fromAudio') : t('c.coach.fromNotes');
  };
  const size = () => fmtBytes(CHORDS.model?.bytes ?? 17_000_000);
  /** Audio clips that play into the insert but could not be read (missing file, not loaded). */
  const unread = () => { const r = res(); return r && !r.needsModel ? r.audioClips - r.audioRead : 0; };
  const nothing = () => { const r = res(); return !!r && r.audioClips === 0 && r.patternClips === 0; };

  return (
    <div class="coach" data-chords-coach>
      <Show when={err()}><div class="note err" role="alert"><DemoMessage text={err()} /></div></Show>
      <Show when={res()} fallback={<Show when={loading()}><div class="coach-msg"><div class="spin" />{t('c.coach.reading')}</div></Show>}>
        <Show when={res()!.needsModel}>
          <div class="chords-box coach-model">
            <span>{t('c.coach.model', { size: size() })}</span>
            <Show when={CHORDS.download != null} fallback={
              <div class="row" style={{ 'justify-content': 'flex-end', gap: '8px' }}>
                <Show when={CHORDS.error}><span class="chords-err" role="alert"><DemoMessage text={CHORDS.error} /></span></Show>
                <button title={t('u.download')} class="smallbtn primary" data-chords-download onClick={() => void installChordModel().then(ok => { if (ok) setInstalled(n => n + 1); })}>
                  {CHORDS.error ? t('d.stems.retry') : t('d.chords.download', { size: size() })}
                </button>
              </div>
            }>
              <div class="stems-bar" role="progressbar" aria-label={t('d.chords.downloading')} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((CHORDS.download ?? 0) * 100)}>
                <div style={{ width: (CHORDS.download ?? 0) * 100 + '%' }} />
              </div>
            </Show>
          </div>
        </Show>
        <Show when={chords().length} fallback={
          <Show when={!res()!.needsModel}>
            <div class="coach-msg">{t(nothing() ? 'c.coach.empty' : 'c.coach.none', { insert: insert() ? insName(insert()!) : '' })}</div>
          </Show>
        }>
          <div class="coach-main">
            <ChordCard role="now" chord={now()} capo={capo()} shapes={shapes()} flats={flats()} />
            <div class="coach-next">
              <div class="coach-count">
                <span class="lab">{t('c.coach.next').toUpperCase()}</span>
                <span class="mono" data-coach-left>{next() ? (left() <= 1 ? t('c.coach.inBeat') : t('c.coach.inBeats', { n: left() })) : ''}</span>
              </div>
              <div class="coach-bar"><div ref={bar} /></div>
              <ChordCard role="next" chord={next()} capo={capo()} shapes={shapes()} flats={flats()} />
            </div>
          </div>
          <div class="coach-strip" aria-label={t('c.coach.strip')}>
            <div class="coach-lane" ref={lane}>
              <For each={chords()}>{(c, i) => (
                <div class={['coach-seg', { on: i() === cur(), nx: i() === nxt() }]} style={{ left: c.start * PXB + 'px', width: Math.max(2, (c.end - c.start) * PXB - 2) + 'px' }}
                  title={`${shapes() ? t('c.coach.soundsAs', { name: c.name }) : c.name} · ${c.end - c.start} ${c.from === 'audio' ? t('c.coach.fromAudio') : t('c.coach.fromNotes')}`}>{label(c)}</div>
              )}</For>
            </div>
            <div class="coach-head" style={{ left: LEAD * PXB + 'px' }} />
          </div>
        </Show>
      </Show>
      <div class="ctlrow">
        {props.controls}
        <div style={{ flex: 1 }} />
        <Show when={unread()}>{n => <span class="coach-foot warn" data-coach-unread>{t('c.coach.unread', { n: n() })}</span>}</Show>
        <Show when={chords().length}>
          <span class="coach-foot">{(chords().length === 1 ? t('c.coach.count1') : t('c.coach.count', { n: chords().length })) + ' · ' + source()}</span>
        </Show>
      </div>
    </div>
  );
}

function ChordCard(props: { role: 'now' | 'next'; chord: CoachChord | null; capo: number; shapes: boolean; flats: boolean }) {
  const shape = createMemo(() => (props.chord ? guitarShape(props.chord.root, props.chord.quality, props.capo) : null));
  return (
    <div class={['coach-card', props.role]} data-coach={props.role}>
      <Show when={props.role === 'now'}><span class="lab">{t('c.coach.now').toUpperCase()}</span></Show>
      <div class="coach-name" data-coach-name>
        {props.chord ? (props.shapes ? shapeName(props.chord.root, props.chord.quality, props.capo, props.flats) : props.chord.name)
          : props.role === 'now' ? t('c.coach.noChord') : t('c.coach.end')}
      </div>
      <Show when={props.shapes && props.chord}>{c => <span class="coach-sub" data-coach-sounds>{t('c.coach.soundsAs', { name: c().name })}</span>}</Show>
      <Show when={props.chord}>{c => (
        <div class="coach-play">
          <div class="coach-inst" title={t('c.coach.pianoTip')}>
            <span class="lab">{t('c.coach.piano').toUpperCase()}</span>
            <Piano keys={c().keys} small={props.role === 'next'} flats={props.flats} />
            <span class="coach-sub mono" data-coach-keys>{handsText(c().keys, props.flats)}</span>
          </div>
          <div class="coach-inst" title={t('c.coach.guitarTip')}>
            <span class="lab">{t('c.coach.guitar').toUpperCase()}</span>
            <Show when={shape()} fallback={<span class="coach-sub">{t('c.coach.noShape')}</span>}>
              {s => <>
                <Guitar shape={s()} small={props.role === 'next'} />
                <span class="coach-sub mono" data-coach-shape>{props.capo && !props.shapes ? t('c.coach.capoShape', { n: props.capo, name: shapeName(c().root, c().quality, props.capo, props.flats) }) : shapeText(s())}</span>
              </>}
            </Show>
          </div>
        </div>
      )}</Show>
    </div>
  );
}

/** "L Eb · R Bb Eb G": the left hand's root, then the right hand's keys, low to high. */
export function handsText(keys: number[], flats: boolean): string {
  const n = (k: number) => chordName(k, 'maj', flats);
  return `${t('c.coach.left')} ${n(keys[0])} · ${t('c.coach.right')} ${keys.slice(1).map(n).join(' ')}`;
}

/** A keyboard over the octaves of `keys`: the bass (left hand) darker, the chord (right hand) lit. */
export function Piano(props: { keys: number[]; small?: boolean; flats?: boolean }) {
  const name = (k: number) => chordName(k, 'maj', !!props.flats);
  const geo = createMemo(() => {
    const [lo, hi] = pianoRange(props.keys);
    const ww = props.small ? 10 : 14, wh = props.small ? 40 : 54;
    const whites: number[] = [], blacks: { k: number; x: number }[] = [];
    for (let k = lo; k <= hi; k++) {
      if (isBlackKey(k)) blacks.push({ k, x: whites.length * ww - ww * 0.32 });
      else whites.push(k);
    }
    return { ww, wh, whites, blacks, w: whites.length * ww };
  });
  const role = (k: number) => (props.keys[0] === k ? 'bass' : props.keys.includes(k) ? 'tone' : '');
  return (
    <svg class="coach-piano" width={geo().w + 1} height={geo().wh + 1} viewBox={`0 0 ${geo().w + 1} ${geo().wh + 1}`} role="img"
      aria-label={props.keys.map(k => name(k) + (Math.floor(k / 12) - 1)).join(' ')}>
      <For each={geo().whites}>{(k, i) => (
        <rect x={i() * geo().ww + 0.5} y={0.5} width={geo().ww - 1} height={geo().wh} rx={2} class={['wk', role(k)].join(' ')} />
      )}</For>
      <For each={geo().blacks}>{b => (
        <rect x={b.x + 0.5} y={0.5} width={geo().ww * 0.64} height={geo().wh * 0.6} rx={1.5} class={['bk', role(b.k)].join(' ')} />
      )}</For>
    </svg>
  );
}

/** A chord box: strings low E (left) to high E, the nut (or the first fret shown) on top. */
export function Guitar(props: { shape: GuitarShape; small?: boolean }) {
  const g = () => {
    const sx = props.small ? 11 : 14, fy = props.small ? 13 : 17, top = 14, left = 16;
    return { sx, fy, top, left, w: left + sx * 5 + 10, h: top + fy * 5 + 4 };
  };
  const x = (s: number) => g().left + s * g().sx;
  const y = (f: number) => g().top + (f - props.shape.base + 0.5) * g().fy;
  return (
    <svg class="coach-guitar" width={g().w} height={g().h} viewBox={`0 0 ${g().w} ${g().h}`} role="img" aria-label={shapeText(props.shape)}>
      <For each={[0, 1, 2, 3, 4, 5]}>{f => <line x1={x(0)} x2={x(5)} y1={g().top + f * g().fy} y2={g().top + f * g().fy} class={f === 0 && props.shape.base === 1 ? 'nut' : 'fret'} />}</For>
      <For each={[0, 1, 2, 3, 4, 5]}>{s => <line x1={x(s)} x2={x(s)} y1={g().top} y2={g().top + 5 * g().fy} class="str" />}</For>
      <Show when={props.shape.base > 1}><text x={2} y={y(props.shape.base) + 4} class="fn">{props.shape.base}</text></Show>
      <Show when={props.shape.barre}>{b => (
        <rect x={x(b().from) - 5} y={y(b().fret) - 5} width={x(5) - x(b().from) + 10} height={10} rx={5} class="dot" />
      )}</Show>
      <For each={props.shape.frets}>{(f, s) => (
        f < 0 ? <text x={x(s())} y={g().top - 4} class="mk">×</text>
          : f === 0 ? <circle cx={x(s())} cy={g().top - 7} r={3.2} class="open" />
            : <circle cx={x(s())} cy={y(f)} r={props.small ? 4 : 5} class="dot" />
      )}</For>
    </svg>
  );
}
