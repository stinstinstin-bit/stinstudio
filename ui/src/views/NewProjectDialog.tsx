// The "New project" dialog — one surface for every way to start: an empty project, a
// generated genre sketch (the factory column runs the starter recipes in
// state/starter.ts), or one of the user's saved templates. A genre opens with a
// canonical seed, so the same genre always opens the same sketch; "Generate variation"
// re-rolls the seed for a fresh take of that genre.
import { For, Show } from 'solid-js';
import { createSignal } from '../lib/reactive';
import { t } from '../lib/i18n';
import * as A from '../state/actions';
import { refreshRecent, templates } from '../state/recent';
import { STYLES, STARTER_CANON_SEED, type StarterId } from '../state/starter';
import { setU, U } from '../state/ui';
import { modal } from '../ui/modal';
import { DialogBoundary } from '../ui/PanelBoundary';

export function closeNewProject() { setU('newProjWin', false); }
export function openNewProject() { void refreshRecent(); setU('newProjWin', true); }

// Draw uniformly from the 99,999 non-canonical seeds: a variation must never
// silently generate the canonical sketch, even on an unlucky random draw.
export const variationSeed = (random = Math.random) => {
  const seed = Math.floor(random() * 99999);
  return seed >= STARTER_CANON_SEED ? seed + 1 : seed;
};

type Pick = { kind: 'empty' } | { kind: 'genre'; id: StarterId } | { kind: 'user'; name: string };

export function NewProjectDialog() {
  const [pick, setPick] = createSignal<Pick>({ kind: 'genre', id: 'lofi' });
  const [vary, setVary] = createSignal(false);
  const pickedGenre = (id: StarterId) => { const p = pick(); return p.kind === 'genre' && p.id === id; };
  const pickedUser = (name: string) => { const p = pick(); return p.kind === 'user' && p.name === name; };
  const isGenre = () => pick().kind === 'genre';
  const create = () => {
    const p = pick();
    const done = (ok: boolean) => { if (ok) closeNewProject(); };
    if (p.kind === 'empty') return void A.projectNew().then(done);
    if (p.kind === 'user') return void A.templateNew(p.name).then(done);
    void A.starterCreate(p.id, vary() ? variationSeed() : STARTER_CANON_SEED).then(done);
  };
  return (
    <Show when={U.newProjWin}>
      <DialogBoundary name={t('d.newproj.title')} close={closeNewProject}>
        <div class="overlay" onPointerDown={closeNewProject}>
          <div class="dialog upddlg npdlg" aria-label={t('d.newproj.title')} ref={el => modal(el, { close: closeNewProject })} onPointerDown={e => e.stopPropagation()}>
            <div class="hd"><span>{t('d.newproj.title')}</span><button title={t('u.close')} aria-label={t('d.upd.btn.close')} onClick={() => closeNewProject()}>×</button></div>
            <div class="np-grid">
              <div class="np-col">
                <div class="np-head">{t('d.newproj.emptyHead')}</div>
                <button title={t('u.startWith')} class={'smallbtn sk-gen' + (pick().kind === 'empty' ? ' primary' : '')} aria-pressed={pick().kind === 'empty' ? 'true' : 'false'} onClick={() => setPick({ kind: 'empty' })}>
                  <b>{t('d.newproj.empty')}</b>
                  <span class="sk-desc">{t('d.newproj.emptyDesc')}</span>
                </button>
              </div>
              <div class="np-col">
                <div class="np-head">{t('d.newproj.factoryHead')}</div>
                <div>
                  {STYLES.map(s => (
                    <button title={t('u.startWith')} class={'smallbtn sk-gen' + (pickedGenre(s.id) ? ' primary' : '')} aria-pressed={pickedGenre(s.id) ? 'true' : 'false'} onClick={() => setPick({ kind: 'genre', id: s.id })}>
                      <b>{t(`d.starter.${s.id}`)}</b>
                      <span class="sk-desc">{t(`d.starter.${s.id}Desc`)}</span>
                    </button>
                  ))}
                </div>
              </div>
              <div class="np-col">
                <div class="np-head">{t('d.newproj.myHead')}</div>
                <Show when={templates().length} fallback={<p class="dlgtext muted np-none">{t('d.newproj.none')}</p>}>
                  <div>
                    <For each={templates()}>{r => (
                      <button class={'smallbtn sk-gen' + (pickedUser(r.name) ? ' primary' : '')} aria-pressed={pickedUser(r.name) ? 'true' : 'false'} title={t('a.mn.newTemplate.tip', { name: r.name })} onClick={() => setPick({ kind: 'user', name: r.name })}>
                        <b>{r.name}</b>
                        <Show when={r.bpm != null}><span class="sk-desc">{t('a.mn.draftDetails', { bpm: r.bpm!, n: r.tracks ?? 0 })}</span></Show>
                      </button>
                    )}</For>
                  </div>
                </Show>
              </div>
            </div>
            <div class="dlgfoot">
              <label class="np-vary" title={isGenre() ? t('d.newproj.varyTip') : t('d.newproj.varyOffTip')}>
                <input type="checkbox" disabled={!isGenre()} checked={vary()} onChange={e => setVary(e.currentTarget.checked)} />
                {t('d.newproj.vary')}
              </label>
              <button title={t('u.startWith')} class="smallbtn primary" data-autofocus onClick={create}>{t('d.newproj.create')}</button>
            </div>
          </div>
        </div>
      </DialogBoundary>
    </Show>
  );
}
