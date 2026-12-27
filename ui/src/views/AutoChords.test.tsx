// Auto chords: the Playlist clip menu opens the Harmonize dialog on a song range; "Write chords"
// adds a Chords channel, its chord pattern and the pattern's Playlist clip at the range start in
// one undo step, and a re-run over the same range replaces those chords. The mock serves a canned
// plan (same shape and refusals as the engine's `harmonize_song`); the algorithm is Rust-tested.
import { cleanup, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { t } from '../lib/i18n';
import { newClip } from '../lib/clipOps';
import { syncEngine } from '../test/engine';

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let A: typeof import('../state/actions');
let patternState: typeof import('../state/pattern');
let dlg: typeof import('./HarmonizeDialog');

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  A = await import('../state/actions');
  patternState = await import('../state/pattern');
  dlg = await import('./HarmonizeDialog');
  await syncEngine(mock, store, edit);
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

/** Far past the fixture's song: a melody pattern (C D E C | G G A G) playing from beat `at` for two bars. */
const AT = 512;
async function melodyClip(at = AT) {
  const melodic = patternState.keysChannel(store.allocId());
  const notes = [60, 62, 64, 60, 67, 67, 69, 67].map((p, i) => ({ ch: melodic.id, step: i * 4, len: 4, p }));
  const pt = { id: store.allocId(), name: `Melody ${melodic.id}`, color: '#e0a3da', len: 8, minLen: 8, notes, bar: 4 };
  const clip = newClip(store.allocId(), 0, at, 8, 'pat', pt.id);
  edit.commit([...patternState.addChannelOps([melodic]), { op: 'putPattern', pattern: pt }, { op: 'putClips', clips: [clip] }], 'test melody');
  await syncEngine(mock, store, edit);
  return { pt, clip, ch: melodic.id };
}

async function openSong(from: number, to: number) {
  render(() => <dlg.HarmonizeDialog req={{ kind: 'song', from, to }} onClose={() => {}} />);
  await syncEngine(mock, store, edit);
}
const applyBtn = () => [...document.querySelectorAll('button')].find(b => b.textContent === t('b.pr.harm.apply'))!;

describe('Auto chords range', () => {
  it('takes the loop region when it overlaps the clip, else the clip, widened to whole bars', () => {
    const clip = { start: 5, len: 6 };
    expect(dlg.autoChordsRange({ loop: null, sigPoints: [] }, clip)).toEqual({ from: 4, to: 12 });
    expect(dlg.autoChordsRange({ loop: { a: 8, b: 16 }, sigPoints: [] }, clip)).toEqual({ from: 8, to: 16 });
    // a loop elsewhere in the song does not apply to this clip
    expect(dlg.autoChordsRange({ loop: { a: 32, b: 40 }, sigPoints: [] }, clip)).toEqual({ from: 4, to: 12 });
    // a clip shorter than a bar still gets one whole bar
    expect(dlg.autoChordsRange({ loop: null, sigPoints: [] }, { start: 8, len: 0.5 })).toEqual({ from: 8, to: 12 });
  });
});

describe('the Auto chords dialog', () => {
  it('writes a Chords channel, its pattern and a Playlist clip at the range start in one undo step', async () => {
    const { pt } = await melodyClip();
    const before = { chans: (store.S.project.channels ?? []).length, pats: store.S.project.patterns.length, clips: store.S.project.clips.length };
    const planSpy = vi.spyOn(mock, 'harmonizeSong');
    await openSong(AT, AT + 8);
    await vi.waitFor(() => expect(document.querySelector('.harm-alt')).toBeTruthy());
    expect(planSpy.mock.calls[0][0]).toMatchObject({ from: AT, to: AT + 8 });
    expect(document.querySelector('.harm-dlg .hd span')!.textContent).toBe(t('b.pl.autoChords'));
    expect(document.body.textContent).toContain(t('b.pr.harm.songDest'));

    applyBtn().click();
    await syncEngine(mock, store, edit);
    const chords = (store.S.project.channels ?? []).find(c => c.name === t('b.pr.harm.chordCh') && c.harmonyOf != null)!;
    expect(chords).toBeDefined();
    expect(chords.kind).toBe('keys');
    const cpt = store.S.project.patterns.find(p => p.id === chords.harmonyOf)!;
    expect(cpt.len).toBe(8);
    expect(cpt.notes.length).toBeGreaterThan(0);
    expect(cpt.notes.every(n => n.ch === chords.id)).toBe(true);
    const cclip = store.S.project.clips.find(c => c.kind === 'pat' && c.ref === cpt.id)!;
    expect(cclip).toMatchObject({ start: AT, len: 8 });
    // the melody keeps its own track; the chords go to the first track with room
    expect(cclip.track).not.toBe(0);
    expect(store.S.project.patterns.find(p => p.id === pt.id)!.notes.length).toBe(8);

    await A.undo();
    await syncEngine(mock, store, edit);
    expect((store.S.project.channels ?? []).length).toBe(before.chans);
    expect(store.S.project.patterns.length).toBe(before.pats);
    expect(store.S.project.clips.length).toBe(before.clips);
  });

  it('replaces the chords of an earlier run over the same range and auditions without them', async () => {
    await melodyClip();
    await openSong(AT, AT + 8);
    await vi.waitFor(() => expect(document.querySelector('.harm-alt')).toBeTruthy());
    applyBtn().click();
    await syncEngine(mock, store, edit);
    cleanup();
    const chans = (store.S.project.channels ?? []).length, pats = store.S.project.patterns.length;
    const chords = (store.S.project.channels ?? []).find(c => c.harmonyOf != null && c.name === t('b.pr.harm.chordCh'))!;

    await openSong(AT, AT + 8);
    await vi.waitFor(() => expect(document.querySelector('.harm-alt')).toBeTruthy());
    expect(document.body.textContent).toContain(t('b.pr.harm.destReplace', { name: chords.name }));
    const previewSpy = vi.spyOn(mock, 'harmonizeSongPreview');
    (document.querySelector('.harm-alt .smallbtn') as HTMLButtonElement).click();
    await syncEngine(mock, store, edit);
    expect(previewSpy.mock.calls[0][0]).toMatchObject({ from: AT, to: AT + 8, exclude: chords.id });

    const rows = [...document.querySelectorAll('.harm-alt')] as HTMLElement[];
    rows[rows.length - 1].click();
    applyBtn().click();
    await syncEngine(mock, store, edit);
    expect((store.S.project.channels ?? []).length).toBe(chans);
    expect(store.S.project.patterns.length).toBe(pats);
    expect(store.S.project.patterns.find(p => p.id === chords.harmonyOf)!.notes.every(n => n.ch === chords.id)).toBe(true);
  });

  it('says what to do when nothing melodic plays in the range', async () => {
    await openSong(AT + 64, AT + 72);
    await vi.waitFor(() => expect(document.querySelector('[role=alert]')?.textContent).toBe(t('b.pl.autoChordsNone')));
    expect(document.querySelector('.harm-alt')).toBeNull();
  });

  it('hears only what plays: a melody on a muted track is not heard', async () => {
    await melodyClip();
    const t0 = store.S.project.tracks[0];
    edit.commit([{ op: 'putTrack', track: { ...t0, muted: true } }], 'mute');
    await syncEngine(mock, store, edit);
    await openSong(AT, AT + 8);
    await vi.waitFor(() => expect(document.querySelector('[role=alert]')?.textContent).toBe(t('b.pl.autoChordsNone')));
    // the mock is shared by the file's tests
    await A.undo();
    await syncEngine(mock, store, edit);
  });

  it('writes the chords where they are heard when a track is soloed', async () => {
    await melodyClip(AT + 128);
    const t0 = store.S.project.tracks[0];
    edit.commit([{ op: 'putTrack', track: { ...t0, solo: true } }], 'solo');
    await syncEngine(mock, store, edit);
    await openSong(AT + 128, AT + 136);
    await vi.waitFor(() => expect(document.querySelector('.harm-alt')).toBeTruthy());
    applyBtn().click();
    await syncEngine(mock, store, edit);
    const cclip = store.S.project.clips.find(c => c.kind === 'pat' && c.start === AT + 128 && c.track !== 0)!;
    // the soloed track holds the melody there, so the chords get a new track, soloed beside it
    expect(store.S.project.tracks[cclip.track]).toMatchObject({ solo: true, muted: false });
    expect(cclip.track).not.toBe(0);
    await A.undo();
    await A.undo();
    await syncEngine(mock, store, edit);
  });

  it('does not rewrite chords whose clip was trimmed at its start', async () => {
    await melodyClip(AT + 256);
    await openSong(AT + 256, AT + 264);
    await vi.waitFor(() => expect(document.querySelector('.harm-alt')).toBeTruthy());
    applyBtn().click();
    await syncEngine(mock, store, edit);
    const cclip = store.S.project.clips.find(c => c.kind === 'pat' && c.start === AT + 256 && c.track !== 0)!;
    const chords = (store.S.project.channels ?? []).find(c => c.harmonyOf === cclip.ref)!;
    expect(dlg.songChords({ kind: 'song', from: AT + 256, to: AT + 264 })?.ch).toBe(chords.id);
    // the first bar trimmed away: the clip reads the pattern's second bar
    edit.commit([{ op: 'putClips', clips: [{ ...cclip, start: AT + 260, len: 4, offset: 4 }] }], 'trim');
    await syncEngine(mock, store, edit);
    expect(dlg.songChords({ kind: 'song', from: AT + 260, to: AT + 264 })).toBeNull();
  });

  it('says how long a range may be', async () => {
    await melodyClip();
    await openSong(AT, AT + 4 * 513);
    await vi.waitFor(() => expect(document.querySelector('[role=alert]')?.textContent).toBe(t('b.pl.autoChordsTooLong', { n: '512' })));
  });
});
