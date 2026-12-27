import { DemoMessage } from '../ui/DownloadSynkopa';
// "Import MusicXML": the parts of a score with how full each is, chosen with checkboxes;
// optionally the score's musical time — its key, its meters and its tempo marks (one opt-in
// covers all three: the meters arrive as the score's signature points). Imports as one new
// pattern on the Playlist, or — opened from a channel — one part's notes into that channel.
// One undo step.
import { For, Show } from 'solid-js';
import { createSignal, watch } from '../lib/reactive';
import { be } from '../api/backend';
import { KEYS_DEFAULT_INSTRUMENT, type MusicXmlImportResult, type MusicXmlInfo, type MusicXmlPart } from '../api/types';
import { keysInstrument } from '../lib/keysCatalog';
import { t } from '../lib/i18n';
import { barsText, notesText } from '../lib/pattern';
import { enqueue, resync } from '../state/edit';
import { openRoll, setCurPattern } from '../state/pattern';
import { prefs } from '../state/prefs';
import { S } from '../state/store';
import { say, setU, U } from '../state/ui';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';


export function MusicXmlImport() {
  const [info, setInfo] = createSignal<MusicXmlInfo | null>(null);
  const [err, setErr] = createSignal<string | null>(null);
  const [picked, setPicked] = createSignal<Set<number>>(new Set());
  const [tempo, setTempo] = createSignal(false);
  const [replace, setReplace] = createSignal(true);
  const [busy, setBusy] = createSignal(false);
  // the backend has the import (its reply arrived): submitting again would import the file
  // twice, so the Import button gives way to a state-refresh retry
  const [done, setDone] = createSignal(false);
  let req = 0, importBtn: HTMLButtonElement | undefined;

  /** Whether the score sets musical time at all — a tempo, a key signature or meters (inspect
   *  reports the first one; the import reads the whole meter map). */
  const hasTime = (f: MusicXmlInfo) => f.tempoPoints.length > 0 || f.fifths !== 0 || !!f.mode;
  /** The opt-in is worth it when there is any of that to take: key, meters and tempo marks land
   *  with the notes as one musical decision. */
  const worthTempo = (f: MusicXmlInfo) => hasTime(f);
  const bpmText = (bpm: number) => bpm.toFixed(2).replace(/\.?0+$/, '');
  const into = () => U.musicxmlWin?.into ?? null;
  // the import keeps running once it is on its way: dismissing mid-flight (Cancel, ×, Esc, the
  // overlay) is blocked while busy, so no channel add can plan against the pre-import state and
  // steal the insert the import is claiming (Route new channels to a free mixer insert)
  const dismiss = () => setU('musicxmlWin', null);
  const close = () => { if (!busy()) dismiss(); };
  watch(() => U.musicxmlWin?.path, path => {
    setInfo(null); setErr(null); setPicked(new Set<number>());
    setDone(false); pending = null;
    if (!path) return;
    const id = ++req;
    be().musicxmlInspect(path).then(f => {
      if (id !== req) return;
      setInfo(f);
      const withNotes = f.parts.filter(p => p.notes > 0);
      // into a channel: the first part with notes
      setPicked(new Set(into() ? [withNotes[0]?.index].filter((x): x is number => x != null) : withNotes.map(p => p.index)));
      // a fresh project takes the score's musical time; one with an arrangement keeps its own
      setTempo(hasTime(f) && worthTempo(f) && !S.project.clips.length);
      queueMicrotask(() => importBtn?.focus());
    }).catch(e => { if (id === req) setErr(String(e)); });
  });

  const toggle = (p: MusicXmlPart) => setPicked(s => {
    if (into()) return new Set([p.index]);
    const n = new Set(s); if (n.has(p.index)) n.delete(p.index); else n.add(p.index); return n;
  });
  const becomes = () => {
    if (into()) return t('d.xml.intoCh', { name: S.project.channels?.find(c => c.id === into()!.ch)?.name ?? '?' });
    return keysInstrument(KEYS_DEFAULT_INSTRUMENT)?.name ?? 'Grand Piano';
  };
  const fileName = () => (U.musicxmlWin?.path.split(/[\\/]/).pop() ?? '');

  const run = async () => {
    const w = U.musicxmlWin, f = info();
    if (!w || !f || busy() || done() || !picked().size) return;
    setBusy(true);
    try {
      await enqueue(() => Promise.resolve());
      const parts = [...picked()].sort((a, b) => a - b);
      const r = await be().musicxmlImport(w.into
        ? { path: w.path, parts, into: { ...w.into, replace: replace() } }
        : { path: w.path, parts, setTempo: tempo(), beat: w.beat, track: w.track, routeFree: prefs().routeFreeInsert });
      setDone(true);
      pending = { r, w, f };
      await finish(r, w, f);
    } catch (e) { setErr(String(e)); }
    finally { setBusy(false); }
  };

  /** What an import needs before it counts as done: the state dialog waits for. */
  let pending: { r: MusicXmlImportResult; w: NonNullable<typeof U.musicxmlWin>; f: MusicXmlInfo } | null = null;

  /**
   * The import's fresh state must be on screen before the dialog goes: dismissing on stale
   * state is what would let a channel add plan against the pre-import project (and with
   * "route new channels to a free mixer insert", steal the insert the import claimed). The
   * state event may already be here; a read that fails retries below. When the reads keep
   * failing, the dialog stays open with a pending-state line and the Retry button — leaving is
   * an informed choice, importing again is not possible.
   */
  const finish = async (r: MusicXmlImportResult, w: NonNullable<typeof U.musicxmlWin>, f: MusicXmlInfo) => {
    let fresh = S.revision >= r.revision;
    for (let k = 0; !fresh && k < 5; k++) {
      await resync();
      fresh = S.revision >= r.revision;
      if (!fresh && k < 4) await new Promise(res => setTimeout(res, 250));
    }
    if (!fresh) { setErr(t('d.xml.stale')); return; }
    setErr(null);
    dismiss();
    const name = w.path.split(/[\\/]/).pop() ?? '';
    if (w.into) { say(t('d.xml.saidInto', { n: r.notes ?? 0 })); return; }
    setCurPattern(r.patternId, true);
    const took = r.tempoSet
      ? ' · ' + (f.tempoPoints.length ? t('d.xml.saidTempo', { bpm: bpmText(f.tempoPoints[0].bpm) }) : t('d.xml.saidKey'))
      : '';
    say(t('d.xml.said', { name, n: r.channelIds.length, bars: barsText((r.len ?? 4) / (r.bar ?? 4)) }) + took);
    openRoll(r.channelIds[0]);
  };

  /** The pending-state line's button: another read of the landed import, never a re-import. */
  const retry = async () => {
    if (!pending || busy()) return;
    setBusy(true);
    try { await finish(pending.r, pending.w, pending.f); }
    catch (e) { setErr(String(e)); }
    finally { setBusy(false); }
  };

  return (
    <Show when={U.musicxmlWin}>
      <DialogBoundary name={t('d.ui.pn.musicxml')} close={close}>
      <div class="overlay" onPointerDown={close}>
        <div class="dialog mididlg" aria-label={t('d.xml.title', { name: fileName() })} ref={el => modal(el, { close })} onPointerDown={e => e.stopPropagation()}
          onKeyDown={e => { if (e.key === 'Enter' && !e.repeat && (e.target as HTMLElement).tagName !== 'BUTTON') { e.preventDefault(); void run(); } }} data-musicxml-dialog>
          <div class="hd">
            <span title={U.musicxmlWin?.path}>{into() ? t('d.xml.titleInto', { name: fileName() }) : t('d.xml.title', { name: fileName() })}</span>
            <button title={t('u.close')} disabled={busy()} onClick={close} aria-label={t('d.xml.cancel')}>×</button>
          </div>
          <Show when={!info() && !err()}><div class="row" style={{ gap: '8px', padding: '18px 0', color: 'var(--fg3)' }}><span class="spin" />{t('d.xml.reading')}</div></Show>
          <Show when={info()}>
            {f => (
              <>
                <div class="note">{[
                  f().tempoPoints.length
                    ? bpmText(f().tempoPoints[0].bpm) + ' BPM' + (f().tempoPoints.length > 1 ? ' · ' + t('d.xml.tempoChanges', { n: f().tempoPoints.length }) : '')
                    : t('d.xml.noTempo'),
                  `${f().num}/${f().den}`, t('d.xml.parts', { n: f().parts.length }),
                ].join(' · ')}</div>
                <ul class="midilist" role={into() ? 'radiogroup' : 'group'}>
                  <For each={f().parts}>
                    {p => (
                      <li class={{ off: !picked().has(p.index), empty: !p.notes }}>
                        <label class="row">
                          <input title={t('u.importPart')} type={into() ? 'radio' : 'checkbox'} name="scorepart" checked={picked().has(p.index)} disabled={!p.notes || busy()} onChange={() => toggle(p)} />
                          <span class="midiname" title={p.name}>{p.name}</span>
                          <Show when={p.staves > 1}><span class="tag9" title={t('d.xml.stavesTip')}>×{p.staves}</span></Show>
                          <span class="note mono">{barsText(p.measures)}</span>
                          <span class="note mono">{notesText(p.notes)}</span>
                        </label>
                        <div class="midito note" title={becomes()}>→ {becomes()}</div>
                      </li>
                    )}
                  </For>
                </ul>
                <Show when={into()} fallback={
                  <Show when={hasTime(f()) && worthTempo(f())}>
                    <label class="row midiopt"><input title={t('u.importOpt')} type="checkbox" checked={tempo()} disabled={busy()} onChange={e => setTempo(e.currentTarget.checked)} />
                      {f().tempoPoints.length
                        ? t('d.xml.tempo', { bpm: bpmText(f().tempoPoints[0].bpm), now: f().projectBpm.toFixed(2).replace(/\.?0+$/, '') })
                        : t('d.xml.withKey')}</label>
                  </Show>
                }>
                  <label class="row midiopt"><input title={t('u.importOpt')} type="checkbox" checked={replace()} disabled={busy()} onChange={e => setReplace(e.currentTarget.checked)} />{t('d.xml.replace')}</label>
                </Show>
              </>
            )}
          </Show>
          <Show when={err()}><div class="note err" style={{ 'margin-top': '8px' }}><DemoMessage text={err()} /></div></Show>
          <div class="dlgfoot">
            <button title={t('u.cancel')} class="smallbtn" disabled={busy()} onClick={close}>{t('d.xml.cancel')}</button>
            {/* once the import has gone through, Import gives way to the state-refresh retry:
                another submit would import the file twice */}
            <Show when={!done()} fallback={
              <button title={t('u.retry')} ref={importBtn} class="smallbtn primary" onClick={() => void retry()}>{t('d.xml.retry')}</button>
            }>
              <button title={t('u.importGo')} ref={importBtn} class="smallbtn primary" disabled={!info() || !picked().size || busy()} onClick={() => void run()}>
                {busy() ? t('d.xml.importing') : t('d.xml.import', { n: picked().size })}
              </button>
            </Show>
          </div>
        </div>
      </div>
      </DialogBoundary>
    </Show>
  );
}
