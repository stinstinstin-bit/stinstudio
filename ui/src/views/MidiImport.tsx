import { DemoMessage } from '../ui/DownloadSynkopa';
// "Import MIDI": the parts of a .mid file (track × channel) with what each becomes in StinStudio,
// chosen with checkboxes; optionally the file's musical time — its tempo and its meter map
// (one opt-in covers both: the meters arrive as the file's signature points). Imports as one
// new pattern on the Playlist, or — opened from a channel — one part's notes into that
// channel. One undo step.
import { For, Show } from 'solid-js';
import { createSignal, watch } from '../lib/reactive';
import { be } from '../api/backend';
import { KEYS_DEFAULT_INSTRUMENT, type MidiImportResult, type MidiInfo, type MidiPart } from '../api/types';
import { keysInstrument } from '../lib/keysCatalog';
import { t } from '../lib/i18n';
import { barsText, notesText } from '../lib/pattern';
import { tName } from '../lib/i18n';
import { enqueue, resync } from '../state/edit';
import { openRoll, setCurPattern } from '../state/pattern';
import { prefs } from '../state/prefs';
import { S } from '../state/store';
import { say, setU, U } from '../state/ui';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';


export function MidiImport() {
  const [info, setInfo] = createSignal<MidiInfo | null>(null);
  const [err, setErr] = createSignal<string | null>(null);
  const [picked, setPicked] = createSignal<Set<number>>(new Set());
  const [tempo, setTempo] = createSignal(false);
  const [replace, setReplace] = createSignal(true);
  const [busy, setBusy] = createSignal(false);
  // the backend has the import (its reply arrived): submitting again would import the file
  // twice, so the Import button gives way to a state-refresh retry
  const [done, setDone] = createSignal(false);
  let req = 0, importBtn: HTMLButtonElement | undefined;

/** Whether the file sets musical time at all — a tempo (at tick 0 or later) or a meter map
 *  (one opt-in covers both). */
const hasTime = (f: MidiInfo) => f.bpm != null || f.tempoPoints.length > 0 || (f.sigPoints?.length ?? 0) > 0;
/** Why the opt-in is worth it: a map is a reason on its own — the tempo map's changes and
 *  the meters land with the notes; a bare tick-0 tempo only when it differs from the
 *  project's. */
const worthTempo = (f: MidiInfo) =>
  f.tempoPoints.length > 0 || (f.sigPoints?.length ?? 0) > 0 || (f.bpm != null && Math.abs(f.bpm - f.projectBpm) > 0.005);
/** The file's meters as they read ("7/8 · 3/4"). */
const meterList = (f: MidiInfo) => (f.sigPoints ?? []).map(s => `${s.num}/${s.den}`).join(' · ');
const bpmText = (f: MidiInfo) => f.bpm?.toFixed(2).replace(/\.?0+$/, '') ?? '';
const into = () => U.midiWin?.into ?? null;
  // the import keeps running once it is on its way: dismissing mid-flight (Cancel, ×, Esc, the
  // overlay) is blocked while busy, so no channel add can plan against the pre-import state and
  // steal the insert the import is claiming (Route new channels to a free mixer insert)
  const dismiss = () => setU('midiWin', null);
  const close = () => { if (!busy()) dismiss(); };
  watch(() => U.midiWin?.path, path => {
    setInfo(null); setErr(null); setPicked(new Set<number>());
    setDone(false); pending = null;
    if (!path) return;
    const id = ++req;
    be().midiInspect(path).then(f => {
      if (id !== req) return;
      setInfo(f);
      const withNotes = f.parts.filter(p => p.notes > 0);
      // into a channel: the first melodic part (drum notes rarely belong in a pitched channel)
      setPicked(new Set(into() ? [(withNotes.find(p => !p.drums) ?? withNotes[0])?.index].filter((x): x is number => x != null) : withNotes.map(p => p.index)));
      // a fresh project takes the file's musical time; one with an arrangement keeps its own
      setTempo(hasTime(f) && worthTempo(f) && !S.project.clips.length);
      queueMicrotask(() => importBtn?.focus());
    }).catch(e => { if (id === req) setErr(String(e)); });
  });

  // into a channel too, several parts may land on it together, each note on its part's MIDI channel (a Chop
  // Multi's parts pick by it)
  const toggle = (p: MidiPart) => setPicked(s => {
    const n = new Set(s); if (n.has(p.index)) n.delete(p.index); else n.add(p.index); return n;
  });
  const becomes = (p: MidiPart) => {
    const b = p.becomes;
    if (into()) return t('d.midi.intoCh', { name: S.project.channels?.find(c => c.id === into()!.ch)?.name ?? '?' });
    if (b.kind === 'drums') return t('d.midi.drums', { list: b.drums.map(d => d.name).join(', ') });
    if (b.kind === 'keys') return keysInstrument(KEYS_DEFAULT_INSTRUMENT)?.name ?? 'Grand Piano';
    return tName(b.preset);
  };
  const fileName = () => (U.midiWin?.path.split(/[\\/]/).pop() ?? '');

  const run = async () => {
    const w = U.midiWin, f = info();
    if (!w || !f || busy() || done() || !picked().size) return;
    setBusy(true);
    try {
      await enqueue(() => Promise.resolve());
      const parts = [...picked()].sort((a, b) => a - b);
      const r = await be().midiImport(w.into
        ? { path: w.path, parts, into: { ...w.into, replace: replace() } }
        : { path: w.path, parts, setTempo: tempo(), beat: w.beat, track: w.track, routeFree: prefs().routeFreeInsert });
      setDone(true);
      pending = { r, w, f };
      await finish(r, w, f);
    } catch (e) { setErr(String(e)); }
    finally { setBusy(false); }
  };

  /** What an import needs before it counts as done: the state dialog waits for. */
  let pending: { r: MidiImportResult; w: NonNullable<typeof U.midiWin>; f: MidiInfo } | null = null;

  /**
   * The import's fresh state must be on screen before the dialog goes: dismissing on stale
   * state is what would let a channel add plan against the pre-import project (and with
   * "route new channels to a free mixer insert", steal the insert the import claimed). The
   * state event may already be here; a read that fails retries below. When the reads keep
   * failing, the dialog stays open with a pending-state line and the Retry button — leaving is
   * an informed choice, importing again is not possible.
   */
  const finish = async (r: MidiImportResult, w: NonNullable<typeof U.midiWin>, f: MidiInfo) => {
    let fresh = S.revision >= r.revision;
    for (let k = 0; !fresh && k < 5; k++) {
      await resync();
      fresh = S.revision >= r.revision;
      if (!fresh && k < 4) await new Promise(res => setTimeout(res, 250));
    }
    if (!fresh) { setErr(t('d.midi.stale')); return; }
    setErr(null);
    dismiss();
    const name = w.path.split(/[\\/]/).pop() ?? '';
    if (w.into) { say(t('d.midi.saidInto', { n: r.notes ?? 0 })); return; }
    setCurPattern(r.patternId, true);
    // the backend's import warnings (a clamped tempo point, …) surface where the success
    // line does — the dialog is already closed here
    const warns = r.warnings ?? [];
    const took = r.tempoSet
      ? ' · ' + (f.bpm != null ? t('d.midi.saidTempo', { bpm: bpmText(f) }) : t('d.midi.saidMeter', { list: meterList(f) }))
      : '';
    say(
      t('d.midi.said', { name, n: r.channelIds.length, bars: barsText((r.len ?? 4) / (r.bar ?? 4)) })
      + took
      + (warns.length ? ' · ' + warns[0] + (warns.length > 1 ? t('d.midi.warnMore', { n: warns.length - 1 }) : '') : ''),
    );
    openRoll(r.channelIds.find(id => S.project.channels?.find(c => c.id === id)?.kind !== 'sample') ?? r.channelIds[0]);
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
    <Show when={U.midiWin}>
      <DialogBoundary name={t('d.ui.pn.midi')} close={close}>
      <div class="overlay" onPointerDown={close}>
        <div class="dialog mididlg" aria-label={t('d.midi.title', { name: fileName() })} ref={el => modal(el, { close })} onPointerDown={e => e.stopPropagation()}
          onKeyDown={e => { if (e.key === 'Enter' && !e.repeat && (e.target as HTMLElement).tagName !== 'BUTTON') { e.preventDefault(); void run(); } }} data-midi-dialog>
          <div class="hd">
            <span title={U.midiWin?.path}>{into() ? t('d.midi.titleInto', { name: fileName() }) : t('d.midi.title', { name: fileName() })}</span>
            <button title={t('u.close')} disabled={busy()} onClick={close} aria-label={t('d.midi.cancel')}>×</button>
          </div>
          <Show when={!info() && !err()}><div class="row" style={{ gap: '8px', padding: '18px 0', color: 'var(--fg3)' }}><span class="spin" />{t('d.midi.reading')}</div></Show>
          <Show when={info()}>
            {f => (
              <>
                <div class="note">{[
                  f().bpm != null
                    ? bpmText(f()) + ' BPM'
                    : f().sigPoints?.length ? meterList(f()) : f().tempoChanges > 0 ? t('d.midi.tempoChanges', { n: f().tempoChanges }) : t('d.midi.noTempo'),
                  barsText(Math.ceil(f().end / 4)), t('d.midi.parts', { n: f().parts.length }),
                ].join(' · ')}</div>
                <For each={f().warnings}>{w => <div class="note warn">{w}</div>}</For>
                <ul class="midilist" role="group">
                  <For each={f().parts}>
                    {p => (
                      <li class={{ off: !picked().has(p.index), empty: !p.notes }}>
                        <label class="row">
                          <input title={t('u.importPart')} type="checkbox" name="midipart" checked={picked().has(p.index)} disabled={!p.notes || busy()} onChange={() => toggle(p)} />
                          <span class="midiname" title={p.name}>{p.name}</span>
                          <span class="tag9" title={t('d.midi.chTip')}>{'CH ' + p.channel}</span>
                          <span class="note midigm" title={p.gmName}>{p.gmName}</span>
                          <span class="note mono">{notesText(p.notes)}</span>
                        </label>
                        <div class="midito note" title={becomes(p)}>→ {becomes(p)}</div>
                      </li>
                    )}
                  </For>
                </ul>
                <Show when={into()} fallback={
                  <Show when={hasTime(f()) && worthTempo(f())}>
                    <label class="row midiopt"><input title={t('u.importOpt')} type="checkbox" checked={tempo()} disabled={busy()} onChange={e => setTempo(e.currentTarget.checked)} />
                      {f().bpm != null
                        ? t('d.midi.tempo', { bpm: bpmText(f()), now: f().projectBpm.toFixed(2).replace(/\.?0+$/, '') }) + (f().sigPoints?.length ? ' · ' + t('d.midi.withMeter', { list: meterList(f()) }) : '')
                        : t('d.midi.withMeter', { list: meterList(f()) })}</label>
                  </Show>
                }>
                  <label class="row midiopt"><input title={t('u.importOpt')} type="checkbox" checked={replace()} disabled={busy()} onChange={e => setReplace(e.currentTarget.checked)} />{t('d.midi.replace')}</label>
                </Show>
              </>
            )}
          </Show>
          <Show when={err()}><div class="note err" style={{ 'margin-top': '8px' }}><DemoMessage text={err()} /></div></Show>
          <div class="dlgfoot">
            <button title={t('u.cancel')} class="smallbtn" disabled={busy()} onClick={close}>{t('d.midi.cancel')}</button>
            {/* once the import has gone through, Import gives way to the state-refresh retry:
                another submit would import the file twice */}
            <Show when={!done()} fallback={
              <button title={t('u.retry')} ref={importBtn} class="smallbtn primary" onClick={() => void retry()}>{t('d.midi.retry')}</button>
            }>
              <button title={t('u.importGo')} ref={importBtn} class="smallbtn primary" disabled={!info() || !picked().size || busy()} onClick={() => void run()}>
                {busy() ? t('d.midi.importing') : t('d.midi.import', { n: picked().size })}
              </button>
            </Show>
          </div>
        </div>
      </div>
      </DialogBoundary>
    </Show>
  );
}
