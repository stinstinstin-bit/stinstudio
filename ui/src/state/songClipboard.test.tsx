import { listedPatterns } from '../lib/instrumentTracks';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { Channel, Clip, Project } from '../api/types';
import { syncEngine } from '../test/engine';
import { clipsClip, localAudio, packSongClip, parseSongClip, planClips, type ClipsClip } from '../lib/songClip';

// Copy and paste between two running copies of the app: what one copy puts on the system
// clipboard, what the other takes from it, and what untrusted text on it cannot do.
vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));

let mock: MockBackend;
let store: typeof import('./store');
let ui: typeof import('./ui');
let edit: typeof import('./edit');
let A: typeof import('./actions');
let C: typeof import('./songClipboard');
let N: typeof import('./noteClipboard');
const settle = async () => { for (let i = 0; i < 20; i++) await new Promise(r => setTimeout(r, 0)); await syncEngine(mock, store, edit); };
const P = () => store.S.project;

beforeEach(async () => {
  vi.resetModules();
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  edit = await import('./edit');
  store = await import('./store');
  ui = await import('./ui');
  A = await import('./actions');
  C = await import('./songClipboard');
  N = await import('./noteClipboard');
  await mock.on('state', edit.onStateEvent);
  await mock.projectOpen();
  store.setS('catalog', await mock.fxCatalog());
  await syncEngine(mock, store, edit);
});
afterEach(() => mock.dispose());

const CH = 501, PAT = 601;
/** A pattern clip of another song, playing a channel this one lacks. */
const foreign = (over: Partial<ClipsClip> = {}): ClipsClip => ({
  kind: 'clips', bpm: P().bpm, comps: [], sources: [],
  clips: [{ id: 1, track: 1, start: 8, len: 4, offset: 0, kind: 'pat', ref: PAT, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false }],
  patterns: [{ id: PAT, name: 'Theirs', color: '#ff0000', len: 4, notes: [{ ch: CH, step: 0, len: 2, p: 64, v: 0.5 }] }],
  channels: [{ id: CH, name: 'Their lead', color: '#00ff00' }], ...over,
});

describe('one copy hands over to another', () => {
  it('clips bring their pattern and a channel; the next paste repeats them with notes of their own', async () => {
    const pats = P().patterns.length, chans = P().channels!.length, clips = P().clips.length;
    mock.songClip = packSongClip('other', foreign());
    await C.lookForClip();
    expect(A.hasClipboard()).toBe(true);
    ui.setU('start', 32);
    A.paste();
    await settle();
    expect(P().patterns).toHaveLength(pats + 1);
    expect(P().channels).toHaveLength(chans + 1);
    const lead = P().channels!.find(c => c.name === 'Their lead')!, pt = P().patterns.find(x => x.name === 'Theirs')!;
    expect(pt.notes[0]).toMatchObject({ ch: lead.id, p: 64, step: 0 });
    expect(P().clips.find(c => c.id === ui.U.sel[0])).toMatchObject({ start: 32, len: 4, track: 1, ref: pt.id });
    A.paste();
    await settle();
    const again = P().clips.find(c => c.id === ui.U.sel[0])!;
    expect(again.start).toBe(36);
    expect(P().patterns.find(x => x.id === again.ref)!.notes).toEqual(pt.notes);
    expect(listedPatterns(P())).toHaveLength(pats + 1);
    await mock.undo(); await mock.undo();
    await settle();
    expect([P().patterns.length, P().channels!.length, P().clips.length]).toEqual([pats, chans, clips]);
  });

  it('a clip whose audio cannot be had is left out and said', async () => {
    const audio = { ...foreign().clips[0], kind: 'audio', ref: 9 } as Clip, before = P().clips.length;
    mock.songClip = packSongClip('other', foreign({ clips: [audio], sources: [{ id: 9, name: 'x', path: '//server/share/x.wav', dur: 2 }] }));
    const imp = vi.spyOn(mock, 'importAudio');
    await C.lookForClip(); A.paste(); await settle();
    expect(imp).not.toHaveBeenCalled();
    expect(P().clips).toHaveLength(before);
    expect(ui.U.readout).toContain('left out');
  });

  it('notes land in the note clipboards; its own copy and broken text change nothing', async () => {
    N.setNoteClip([{ ch: 1, step: 0, len: 1, p: 60 }]);
    await settle();
    expect(parseSongClip(mock.songClip)!.clip).toMatchObject({ kind: 'roll', notes: [{ step: 0, len: 1, p: 60 }] });
    const mine = N.noteClip.notes;
    await C.lookForClip();
    expect(N.noteClip.notes).toBe(mine);
    mock.songClip = '{"app":"stinstudio-clip","v":1,"id":"z","kind":"roll","notes":[{"step":"0"}]}';
    await C.lookForClip();
    expect(N.noteClip.notes).toBe(mine);
    mock.songClip = packSongClip('b', { kind: 'roll', notes: [{ ch: 9, step: 4, len: 2, p: 72 }], from: null, at: null });
    await C.lookForClip();
    expect(N.noteClip.notes).toEqual([{ ch: 9, step: 4, len: 2, p: 72 }]);
    mock.songClip = packSongClip('c', { kind: 'rack', notes: [{ ch: 9, step: 8, len: 1 }], from: null, at: null });
    await C.lookForClip();
    expect(N.rackClip.notes).toEqual([{ step: 8, len: 1 }]);
  });

  it('a copy made here wins over what the other copy left before', async () => {
    mock.songClip = packSongClip('other', foreign());
    await C.lookForClip();
    const src = P().clips.find(c => c.kind === 'pat')!, pats = P().patterns.length;
    ui.setU('sel', [src.id]); A.copy(); A.paste(); await settle();
    expect(listedPatterns(P())).toHaveLength(pats);
    const notes = (ref: number) => P().patterns.find(x => x.id === ref)!.notes;
    expect(notes(P().clips.find(c => c.id === ui.U.sel[0])!.ref)).toEqual(notes(src.ref));
  });
});

describe('parseSongClip', () => {
  it('refuses what is not ours and leaves out what is out of range', () => {
    for (const bad of [null, '', 'hello', '[]', '{}', '{"app":"other","v":1,"id":"a","kind":"roll","notes":[]}', packSongClip('a', foreign()).replace('"v":1', '"v":2')]) expect(parseSongClip(bad)).toBeNull();
    const c = foreign();
    c.patterns[0].notes.push({ ch: CH, step: -1, len: 1 }, { ch: CH, step: 0, len: 1e9 }, { ch: CH, step: 1, len: 1, p: 900, v: 7, lyric: 'a\nb' });
    c.clips.push({ ...c.clips[0], kind: 'auto' }, { ...c.clips[0], start: -4 }, { ...c.clips[0], insert: 77 });
    const got = parseSongClip(packSongClip('a', c))!.clip as ClipsClip;
    expect(got.patterns[0].notes).toEqual([{ ch: CH, step: 0, len: 2, p: 64, v: 0.5 }, { ch: CH, step: 1, len: 1, lyric: 'a b' }]);
    expect(got.clips).toHaveLength(2);
    expect('insert' in got.clips[1]).toBe(false);
  });
  it('imports only audio files on this computer', () => {
    expect(['/a/b.wav', 'C:\\x\\y.FLAC', '/a/beat.MP4', '/a/beat.m4a'].map(localAudio)).toEqual([true, true, true, true]);
    expect(['//srv/a.wav', '\\\\srv\\a.wav', 'a.wav', '/etc/passwd', 'https://x/y.wav'].some(localAudio)).toBe(false);
  });
});

describe('planClips', () => {
  const none = () => { throw new Error('no channel is made'); };
  it('the same song needs nothing new', () => {
    const p = store.rawOf(P()), clips = p.clips.filter(c => c.kind !== 'comp' && c.kind !== 'auto');
    const c = parseSongClip(packSongClip('a', clipsClip(p, clips)!))!.clip as ClipsClip;
    const plan = planClips(p, c, new Map(c.sources.map(s => [s.id, s.id])), () => 9999, none, () => []);
    expect(plan.ops).toEqual([]);
    expect(plan.clips.map(x => x.ref)).toEqual(clips.map(x => x.ref));
  });
  it('audio keeps its speed at another tempo, takes get ids of their own', () => {
    const p = { bpm: 120, patterns: [], channels: [] as Channel[], clips: [], tracks: [], sources: [{ id: 70, dur: 60 }] } as unknown as Project;
    const base = foreign().clips[0];
    let id = 100;
    const plan = planClips(p, foreign({
      bpm: 60, clips: [{ ...base, kind: 'audio', ref: 9 }, { ...base, kind: 'comp', ref: 5 }], patterns: [],
      comps: [{ id: 5, name: 'V', xfade: 0.01, takes: [{ id: 1, name: 'a', ref: 9, start: 0, len: 4, offset: 0 }, { id: 2, name: 'b', ref: 8, start: 0, len: 4, offset: 0 }], regions: [{ take: 1, from: 0, to: 2 }, { take: 2, from: 2, to: 4 }] }],
    }), new Map([[9, 70]]), () => id++, none, () => []);
    expect(plan.clips[0]).toMatchObject({ ref: 70, len: 8 });
    expect(plan.ops).toEqual([{ op: 'putComp', comp: expect.objectContaining({ id: 101, takes: [expect.objectContaining({ id: 100, ref: 70 })], regions: [{ take: 100, from: 0, to: 2 }] }) }]);
  });
});
