import { beforeAll, describe, expect, it, vi } from 'vitest';
import { MockBackend } from './mock';
import { demoProject, emptyProject, starterProject, FACTORY_KIT, FACTORY_LISTED_FILES, factoryFile, libPath } from '../lib/factory';
import { migrateProject } from '../lib/pattern';
import type { Channel, ExportProgress, ExportStemsResult } from './types';

// the mock publishes itself on `window` for dev tools; node has none
beforeAll(() => { vi.stubGlobal('window', {}); });

describe('standard library in the mock', () => {
  it('lists the standard library first, with groups and root keys', async () => {
    const be = new MockBackend();
    const { kits } = await be.libraryList();
    expect(kits[0]).toMatchObject({ id: FACTORY_KIT, installed: true, count: FACTORY_LISTED_FILES.length });
    const files = (await be.libraryFiles({ kit: FACTORY_KIT })).files;
    expect(files).toHaveLength(FACTORY_LISTED_FILES.length);
    expect(files.find(f => f.name === 'Marimba Low')).toMatchObject({ group: 'Tonal', root: 36, path: libPath('marimba-low.flac') });
    expect(files.find(f => f.name === 'Trap Kick Rack')).toMatchObject({ group: 'Kicks', path: libPath('kick-trap-rack.flac') });
    expect(files.find(f => f.name === '808 Zay Warm')).toMatchObject({ group: '808', root: 24, pitched: true, path: libPath('bass-808-zay.flac') });
    const unlisted = libPath('bass-808-drive.flac');
    expect(files.some(f => f.path === unlisted)).toBe(false);
    expect(factoryFile(unlisted)).toMatchObject({ group: '808', name: '808 Bass Drive' });
  });
  it('keeps a library file as one source however often it is imported', async () => {
    const be = new MockBackend();
    await be.projectNew();
    const before = (await be.getState()).project.sources.length;
    const a = await be.importAudio({ paths: [libPath('triangle.flac')] });
    const b = await be.importAudio({ paths: [libPath('triangle.flac')], track: 2, beat: 4 });
    expect(b.sourceIds).toEqual(a.sourceIds);
    const p = (await be.getState()).project;
    expect(p.sources).toHaveLength(before + 1);
    expect(p.sources.find(s => s.id === a.sourceIds[0])).toMatchObject({ name: 'Triangle', path: 'lib:Standard/triangle.flac' });
    expect(p.clips.filter(c => c.kind === 'audio' && c.ref === a.sourceIds[0])).toHaveLength(1);
    // the starter kit's own file is found too
    const kick = await be.importAudio({ paths: [libPath('kick-808-short.flac')] });
    expect((await be.getState()).project.sources).toHaveLength(before + 1);
    expect(p.channels!.some(c => c.kind === 'sample' && c.source === kick.sourceIds[0])).toBe(true);
    // an ordinary file is a new source every time, as in the engine
    await be.importAudio({ paths: ['C:\\\\loops\\\\beat.wav'] });
    await be.importAudio({ paths: ['C:\\\\loops\\\\beat.wav'] });
    expect((await be.getState()).project.sources).toHaveLength(before + 3);
  });
  it('starts new projects like the engine: empty with the starter kit, or the demo project', async () => {
    const be = new MockBackend();
    const empty = (await be.projectNew()).project;
    expect(empty).toEqual(starterProject());
    // its first tracks play the kit; everything else is the empty project
    expect(empty.tracks.slice(0, 5).map(t => t.instrument ?? null)).toEqual([...empty.channels!.map(c => c.id), null]);
    expect({ ...empty, tracks: [] }).toEqual({ ...emptyProject(), tracks: [] });
    expect(empty.channels!.map(c => c.name)).toEqual(['Kick', 'Clap', 'Hat', 'Snare']);
    expect(empty.inserts.find(m => m.id === 0)?.fx).toEqual([]);
    const demo = (await be.projectNew(true)).project;
    expect(demo).toEqual(demoProject());
    expect(demo.bpm).toBe(91);
    const other = (await be.projectNew('obsidian')).project;
    expect(other.bpm).toBe(136);
    for (const song of [demo, other]) expect(song.inserts.find(m => m.id === 0)?.fx.some(f => f.type === 'limit' && !f.bypass)).toBe(true);
    expect(demo.sources.every(s => s.path.startsWith('lib:Standard/'))).toBe(true);
    for (const p of [empty, demo, other]) { const q = structuredClone(p); migrateProject(q); expect(q).toEqual(p); }
  });
});

describe('pattern export in the mock (#125)', () => {
  const opts = { useLoop: false, tail: 2, sampleRate: 48000 };
  it('renders the current pattern with an empty Playlist, over the pattern, and leaves the project as it was', async () => {
    const be = new MockBackend();
    await be.projectNew();
    const st = await be.getState();
    const [kick] = st.project.channels!;
    const pt = st.project.patterns[0];
    await be.applyOps([{ op: 'putPattern', pattern: { ...pt, notes: [{ ch: kick.id, step: 0, len: 1, trig: true }] } }]);
    const before = (await be.getState()).project;
    expect(before.clips).toEqual([]);
    const song = await be.exportAudio({ ...opts, format: 'wav', wavBits: 32 });
    if (song.cancelled) throw new Error('cancelled');
    expect(song.stats.silent).toBe(true); // what the issue saw: Song of an empty Playlist
    const r = await be.exportAudio({ ...opts, pattern: pt.id, format: 'wav', wavBits: 32 });
    if (r.cancelled) throw new Error('cancelled');
    expect(r.stats.silent).toBe(false);
    expect([r.fromBeat, r.toBeat]).toEqual([0, 4]);
    expect((await be.getState()).project).toEqual(before);
    // the starter kit plays into its own inserts: the kick's is a stem of the pattern
    const stems = await be.exportStems({ ...opts, pattern: pt.id, includeMaster: false });
    if (stems.cancelled) throw new Error('cancelled');
    expect(stems.files.map(f => f.name)).toContain('Kick');
  });
  it('refuses a wrapped tail or a pattern that is gone', async () => {
    const be = new MockBackend();
    await expect(be.exportAudio({ ...opts, pattern: 999_999, format: 'wav' })).rejects.toThrow(/no longer exists/);
    const pt = (await be.getState()).project.patterns[0];
    await expect(be.exportAudio({ ...opts, pattern: pt.id, format: 'wav', wrapTail: true })).rejects.toThrow(/wrap/);
  });
});

describe('stem export in the mock', () => {
  const opts = { useLoop: false, tail: 2, sampleRate: 48000, includeMaster: true };
  const done = (r: ExportStemsResult) => { if (r.cancelled) throw new Error('cancelled'); return r; };

  it('writes Master and one file per insert with sound, named after the insert, and reports progress', async () => {
    const be = new MockBackend();
    const seen: ExportProgress[] = [];
    await be.on('export-progress', p => seen.push(p));
    const r = done(await be.exportStems(opts));
    expect(r.files.map(f => f.file)).toEqual(['Master.wav', 'Drums.wav', 'Hats.wav', 'Bass.wav']);
    expect(r.files.map(f => f.master)).toEqual([true, false, false, false]);
    expect(new Set(r.files.map(f => f.stats.seconds)).size).toBe(1); // all the same length
    expect(r.format).toBe('wav');
    await vi.waitFor(() => expect(seen.at(-1)?.stage).toBe('done')); // the mock delivers events on a timer
    expect([...new Set(seen.map(p => p.done))]).toEqual([0, 1, 2, 3, 4]);
    expect(seen[0]).toMatchObject({ total: 4, name: 'Master', stage: 'prepare' });
    expect(seen.at(-1)).toMatchObject({ done: 4, total: 4, name: '', stage: 'done' });
    // like the engine: each file is prepared, rendered with a growing waveform, then written
    const bass = seen.filter(p => p.name === 'Bass');
    expect(bass.map(p => p.stage)).toEqual(['prepare', ...bass.slice(1, -1).map(() => 'render'), 'write']);
    const nonzero = bass.map(p => p.wave.filter(v => v > 0).length);
    expect(nonzero.every((n, i) => i === 0 || n >= nonzero[i - 1])).toBe(true);
    expect(bass.at(-1)!.wave).toHaveLength(240);
    expect(bass.at(-1)!.peak).toBeGreaterThan(0);
  });
  it('reports the progress of a mix export too', async () => {
    const be = new MockBackend();
    const seen: ExportProgress[] = [];
    await be.on('export-progress', p => seen.push(p));
    const { includeMaster: _, ...mix } = opts;
    const r = await be.exportAudio({ ...mix, format: 'wav', wavBits: 16, dither: true });
    expect(r.cancelled).toBeFalsy();
    await vi.waitFor(() => expect(seen.at(-1)?.stage).toBe('done'));
    expect(seen[0]).toMatchObject({ done: 0, total: 1, name: 'Song.wav', stage: 'prepare' });
    const renders = seen.filter(p => p.stage === 'render');
    expect(renders.length).toBeGreaterThan(4);
    expect(renders.every((p, i) => i === 0 || p.beat >= renders[i - 1].beat)).toBe(true);
    expect(seen.at(-1)).toMatchObject({ done: 1, total: 1, stage: 'done' });
  });
  it('uses MP3 for every file including the master', async () => {
    const be = new MockBackend();
    const r = done(await be.exportStems({ ...opts, format: 'mp3', mp3Kbps: 192 }));
    expect(r.format).toBe('mp3');
    expect(r.files.map(f => f.file)).toEqual(['Master.mp3', 'Drums.mp3', 'Hats.mp3', 'Bass.mp3']);
  });
  it('can leave the master out', async () => {
    const be = new MockBackend();
    const r = done(await be.exportStems({ ...opts, includeMaster: false }));
    expect(r.files.map(f => f.file)).toEqual(['Drums.wav', 'Hats.wav', 'Bass.wav']);
  });
  it('refuses when nothing has sound, instead of writing an empty folder', async () => {
    const be = new MockBackend();
    const tracks = (await be.getState()).project.tracks;
    await be.applyOps(tracks.map(t => ({ op: 'putTrack' as const, track: { ...t, muted: true } })));
    await expect(be.exportStems({ ...opts, includeMaster: false })).rejects.toThrow(/nothing to export/);
  });
  it('stops on cancel without a result', async () => {
    const be = new MockBackend();
    const run = be.exportStems(opts);
    await be.exportCancel();
    expect(await run).toEqual({ cancelled: true });
  });
});

// the same cases as crates/engine/tests/make_unique.rs
describe('make unique (audio) in the mock', () => {
  async function setup() {
    const be = new MockBackend();
    await be.projectNew();
    // plain audio tracks on the master
    await be.applyOps((await be.getState()).project.tracks.slice(0, 2).map((t, i) => ({ op: 'putTrack' as const, track: { ...t, name: `Track ${i + 1}`, insert: 0, instrument: undefined } })));
    const r = await be.importAudio({ paths: ['C:\\loops\\guitar.wav'], track: 0, beat: 0 });
    const a = (await be.getState()).project.clips.find(c => c.id === r.clipIds[0])!;
    await be.applyOps([{ op: 'putClips', clips: [{ ...a, id: 70001, start: 4 }, { ...a, id: 70002, track: 1 }] }]);
    return { be, src: r.sourceIds[0], a: a.id };
  }
  const clip = async (be: MockBackend, id: number) => (await be.getState()).project.clips.find(c => c.id === id)!;

  it('gives the clip its own source on a new track with the old routing, in one undo step', async () => {
    const { be, src, a } = await setup();
    const before = structuredClone((await be.getState()).project);
    const r = await be.makeUnique([a]);
    const p = (await be.getState()).project;
    expect(p.sources.find(s => s.id === r.sourceId)).toMatchObject({ name: 'guitar #2', path: p.sources.find(s => s.id === src)!.path });
    expect(r.track).toBe(1);
    expect(p.tracks).toHaveLength(before.tracks.length + 1);
    expect(p.inserts).toEqual(before.inserts);
    expect(p.tracks[1]).toMatchObject({ name: 'guitar #2', insert: 0 });
    expect(r.insertId).toBe(0);
    expect(await clip(be, a)).toMatchObject({ track: 1, ref: r.sourceId });
    expect(await clip(be, 70001)).toMatchObject({ track: 0, ref: src });
    expect(await clip(be, 70002)).toMatchObject({ track: 2, ref: src });
    await be.undo();
    expect((await be.getState()).project).toEqual(before);
  });
  it('moves several clips together and counts names up', async () => {
    const { be, a } = await setup();
    const r = await be.makeUnique([a, 70001]);
    const r2 = await be.makeUnique([70002]);
    const r3 = await be.makeUnique([a]);
    const name = async (id: number) => (await be.getState()).project.sources.find(s => s.id === id)!.name;
    expect([await name(r.sourceId), await name(r2.sourceId), await name(r3.sourceId)]).toEqual(['guitar #2', 'guitar #3', 'guitar #4']);
    expect([r.insertId, r2.insertId, r3.insertId]).toEqual([0, 0, 0]);
  });
  it('keeps a routing the user picked', async () => {
    const { be, a } = await setup();
    const p0 = (await be.getState()).project;
    await be.applyOps([{ op: 'putTrack', track: { ...p0.tracks[0], insert: p0.inserts[3].id } }]);
    const r = await be.makeUnique([a]);
    const p = (await be.getState()).project;
    expect(r.insertId).toBe(p0.inserts[3].id);
    expect(p.tracks[1].insert).toBe(p0.inserts[3].id);
    expect(p.inserts).toHaveLength(p0.inserts.length);
  });
  it('refuses what it cannot do and changes nothing', async () => {
    const { be, a } = await setup();
    const before = structuredClone((await be.getState()).project);
    await expect(be.makeUnique([])).rejects.toThrow();
    await expect(be.makeUnique([999999])).rejects.toThrow();
    await expect(be.makeUnique([a, 70002])).rejects.toThrow(/same track/);
    expect((await be.getState()).project).toEqual(before);
  });
});

// the same journey as app/src/stems_actions.rs + crates/engine/tests/stems.rs
describe('extract stems in the mock', () => {
  async function setup() {
    const be = new MockBackend();
    await be.projectNew();
    const r = await be.importAudio({ paths: ['C:\\loops\\song (3 min).wav'], track: 1, beat: 8 });
    const c = (await be.getState()).project.clips.find(x => x.id === r.clipIds[0])!;
    // the clip plays 30 s..60 s of the song, stretched and transposed
    const spb = 60 / (await be.getState()).project.bpm;
    await be.applyOps([{ op: 'putClips', clips: [{ ...c, offset: 30 / spb * 1.5, len: 30 / spb * 1.5, stretch: 1.5, pitch: 2, gain: -3 }] }]);
    return { be, clipId: c.id, src: r.sourceIds[0], spb };
  }
  it('needs the model, downloads it with progress, then places one track per stem below the clip in one undo step', async () => {
    const { be, clipId, spb } = await setup();
    await expect(be.extractStems(clipId, ['drums'])).rejects.toThrow(/^STEM_MODEL_MISSING:/);
    const seen: number[] = [];
    await be.on('model-progress', p => seen.push(p.done));
    const m = await be.stemsModelInstall();
    expect(m).toMatchObject({ installed: true, stems: ['drums', 'bass', 'other', 'vocals'] });
    expect(seen.at(-1)).toBe((m as { bytes: number }).bytes);
    const before = structuredClone((await be.getState()).project);
    const stages: string[] = [];
    await be.on('stems-progress', p => stages.push(p.stage));
    const r = await be.extractStems(clipId, ['vocals', 'drums']);
    if ('cancelled' in r) throw new Error('cancelled');
    expect(stages[0]).toBe('prepare');
    expect(stages).toContain('separate');
    expect(stages.at(-1)).toBe('place');
    const p = (await be.getState()).project;
    expect(r.track).toBe(2);
    expect(p.tracks.slice(2, 4).map(t => t.name)).toEqual(['song (3 min) – Drums', 'song (3 min) – Vocals']);
    expect(p.tracks).toHaveLength(before.tracks.length + 2);
    const src = p.clips.find(x => x.id === clipId)!;
    expect(src.muted).toBe(true);
    for (const [k, id] of r.clipIds.entries()) {
      const c = p.clips.find(x => x.id === id)!;
      // the stem file starts 3 s before the region: the clip's offset moves by that much
      expect(c).toMatchObject({ track: 2 + k, start: src.start, len: src.len, stretch: 1.5, pitch: 2, gain: -3, muted: false });
      expect(c.offset).toBeCloseTo(3 * 1.5 / spb, 6);
      expect(p.sources.find(s => s.id === c.ref)!.dur).toBeCloseTo(36, 6);
    }
    await be.undo();
    expect((await be.getState()).project).toEqual(before);
  });
  it('cancels without leaving anything, and refuses bad requests', async () => {
    const { be, clipId } = await setup();
    await be.stemsModelInstall();
    const before = structuredClone((await be.getState()).project);
    const job = be.extractStems(clipId, ['bass']);
    await expect(be.extractStems(clipId, ['bass'])).rejects.toThrow(/already/);
    await be.stemsCancel();
    expect(await job).toEqual({ cancelled: true });
    expect((await be.getState()).project).toEqual(before);
    await expect(be.extractStems(clipId, [])).rejects.toThrow(/at least one/);
    await expect(be.extractStems(clipId, ['piano' as never])).rejects.toThrow(/no stem called/);
    await expect(be.extractStems(999999, ['bass'])).rejects.toThrow(/no such clip/);
  });
  it('places nothing when the clip is deleted while it separates', async () => {
    const { be, clipId } = await setup();
    await be.stemsModelInstall();
    const job = be.extractStems(clipId, ['drums']);
    await be.applyOps([{ op: 'removeClips', ids: [clipId] }]);
    await expect(job).rejects.toThrow(/deleted/);
  });
  it('reports a failed download and stays uninstalled', async () => {
    const be = new MockBackend();
    be.stemsOffline = true;
    await expect(be.stemsModelInstall()).rejects.toThrow(/download failed/);
    expect((await be.stemsModelStatus()).installed).toBe(false);
  });
});

describe('routing channels to inserts in the mock (like the engine)', () => {
  it('creates inserts and routes channels to them in one undo step', async () => {
    const be = new MockBackend();
    const p0 = (await be.projectNew()).project;
    const before = structuredClone(p0);
    const [kick, clap] = p0.channels!;
    const last = p0.inserts[p0.inserts.length - 1];
    const fresh = { id: 90001, name: 'Clap', color: '#cfc4cc', vol: 0.7937, pan: 0, muted: false, solo: false, fx: [] };
    await be.applyOps([
      { op: 'putInsert', insert: fresh },
      { op: 'putChannel', channel: { ...kick, insert: last.id } },
      { op: 'putChannel', channel: { ...clap, insert: fresh.id } },
    ], { label: 'Route channels to inserts' });
    const p = (await be.getState()).project;
    expect(p.inserts[p.inserts.length - 1]).toMatchObject({ id: 90001, name: 'Clap' });
    expect(p.channels!.find(c => c.id === kick.id)!.insert).toBe(last.id);
    expect(p.channels!.find(c => c.id === clap.id)!.insert).toBe(90001);
    await be.undo();
    expect((await be.getState()).project).toEqual(before);
  });
  it('refuses a channel routed to an insert that does not exist, changing nothing', async () => {
    const be = new MockBackend();
    const p0 = (await be.projectNew()).project;
    const before = structuredClone(p0);
    await expect(be.applyOps([{ op: 'putChannel', channel: { ...p0.channels![0], insert: 424242 } }])).rejects.toThrow(/insert/);
    expect((await be.getState()).project).toEqual(before);
  });
});

describe('pattern loop in the mock (like the engine)', () => {
  it('starts where asked, loops the range, and keeps its place when the range changes', async () => {
    const be = new MockBackend();
    const p = (await be.getState()).project, pt = p.patterns.find(x => x.len >= 4)!, spb = 60 / p.bpm;
    let now = 1000;
    const clock = vi.spyOn(performance, 'now').mockImplementation(() => now);
    const pos = () => (be as unknown as { patPos(len: number, spb: number): number }).patPos(pt.len, spb);
    try {
      await be.patternPlay(pt.id, { from: 2, range: { a: 1, b: 3 } });
      expect(pos()).toBe(2);
      now += 1000 * spb * 1.5; // 1.5 beats: past the range's end, wrapped
      expect(pos()).toBeCloseTo(1.5);
      await be.patternLoop({ a: 0, b: 1 }); // outside the new range: its start
      expect(pos()).toBe(0);
      now += 1000 * spb * 0.25;
      await be.patternLoop(null); // inside the whole pattern: stays
      expect(pos()).toBeCloseTo(0.25);
      await expect(be.patternPlay(pt.id, { from: NaN })).rejects.toThrow();
      await expect(be.patternLoop({ a: 0, b: Infinity })).rejects.toThrow();
      await expect(be.patternPlay(424242)).rejects.toThrow();
    } finally { clock.mockRestore(); }
  });
});

describe('pattern recording in the mock (like the engine: tests/midi_input.rs)', () => {
  type Inner = { patPos(len: number, spb: number): number; patCount(): number; patRecFrame(): { done: { step: number; len: number }[]; held: { step: number; len: number }[]; offset: number } | null };
  const setup = async () => {
    const be = new MockBackend();
    const p = (await be.projectNew()).project;
    const pt = p.patterns[0], ch = p.channels![0].id, spb = 60 / p.bpm;
    let now = 1000;
    const clock = vi.spyOn(performance, 'now').mockImplementation(() => now);
    const at = (beats: number) => { now += 1000 * spb * beats; };
    const key = (k: number, on: boolean) => be.typingNote({ ch, key: k, vel: 0.8, on });
    const inner = be as unknown as Inner;
    const pat = async () => (await be.getState()).project.patterns.find(x => x.id === pt.id)!;
    return { be, pt, spb, at, key, inner, pat, done: () => clock.mockRestore() };
  };
  it('counts in a bar, then extends the pattern while recording and lands the take as one undo step', async () => {
    const { be, pt, spb, at, key, inner, pat, done } = await setup();
    try {
      const len0 = pt.len, notes0 = pt.notes.length;
      await be.transportSet({ rec: true, countIn: true, recNotes: true });
      await be.patternPlay(pt.id, { from: 0 });
      expect(inner.patCount()).toBe(4);
      at(1); await key(40, true); at(0.5); await key(40, false); // during the count-in: dropped
      expect(inner.patCount()).toBeCloseTo(2.5);
      expect(inner.patPos(len0, spb)).toBe(0);
      at(2.5 + 1); await key(48, true); at(0.5);
      expect(inner.patRecFrame()!.held[0]).toMatchObject({ step: 4, len: 2 });
      await key(48, false);
      at(len0 + 0.5); // past the pattern's end: no wrap
      expect(inner.patPos(len0, spb)).toBeCloseTo(len0 + 2);
      await key(50, true); at(0.25); await key(50, false);
      const f = inner.patRecFrame()!;
      expect(f.done.map(n => n.step)).toEqual([4, (len0 + 2) * 4]);
      expect(inner.patRecFrame()!.done).toEqual([]); // finished notes go once
      await be.patternPlay(null);
      const after = await pat();
      expect(after.notes).toHaveLength(notes0 + 2);
      expect(after.notes.some(n => n.p === 40)).toBe(false);
      expect(after.len).toBe(Math.ceil((len0 + 2.25) / 4) * 4);
      expect((await be.getState()).undoLabel).toBe('Record notes');
      await be.undo();
      expect((await pat()).notes).toHaveLength(notes0);
    } finally { done(); }
  });
  it('a running pattern take refuses another project, so it never lands in it (like the engine)', async () => {
    const { be, pt, at, key, done } = await setup();
    try {
      await be.transportSet({ rec: true, countIn: false, recNotes: true });
      await be.patternPlay(pt.id, { from: 0 });
      at(1); await key(48, true); at(0.5); await key(48, false);
      await expect(be.projectNew()).rejects.toThrow(/recording/);
      await expect(be.templateOpen('x')).rejects.toThrow(/recording/);
      await be.patternPlay(null);
      expect((await be.getState()).undoLabel).toBe('Record notes');
    } finally { done(); }
  });
  it('Record turned off and on during the count-in keeps counting (like the engine)', async () => {
    const { be, pt, spb, at, key, inner, pat, done } = await setup();
    try {
      await be.transportSet({ rec: true, countIn: true, recNotes: true });
      await be.patternPlay(pt.id, { from: 0 });
      at(1);
      await be.transportSet({ rec: false });
      expect(inner.patCount()).toBeCloseTo(3);
      expect(inner.patPos(pt.len, spb)).toBe(0);
      at(1);
      await be.transportSet({ rec: true });
      expect(inner.patCount()).toBeCloseTo(2);
      await key(40, true); at(0.5); await key(40, false); // still counting: dropped
      at(1.5 + 1); await key(48, true); at(0.5); await key(48, false);
      await be.patternPlay(null);
      const notes = (await pat()).notes;
      expect(notes.some(n => n.p === 40)).toBe(false);
      expect(notes.find(n => n.p === 48)!.step).toBeCloseTo(4);
    } finally { done(); }
  });
  it('a loop range overdubs it; stopping in the count-in records nothing; a ruler jump does not count in again', async () => {
    const { be, pt, at, key, inner, pat, done } = await setup();
    try {
      const notes0 = pt.notes.length;
      await be.transportSet({ rec: true, countIn: true, recNotes: true });
      await be.patternPlay(pt.id, { from: 0 });
      at(1); await key(40, true);
      await be.patternPlay(null);
      expect((await pat()).notes).toHaveLength(notes0);
      expect((await be.getState()).undoLabel).not.toBe('Record notes');
      await be.patternPlay(pt.id, { from: 0, range: { a: 0, b: 4 } });
      at(4); // the count-in
      await be.patternPlay(pt.id, { from: 1, range: { a: 0, b: 4 } }); // a jump
      expect(inner.patCount()).toBe(0);
      at(3.5); await key(50, true); at(0.25); await key(50, false); // beat 0.5 of the next pass
      await be.patternPlay(null);
      const n50 = (await pat()).notes.find(n => n.p === 50)!;
      expect(n50.step).toBeCloseTo(2);
    } finally { done(); }
  });
});

describe('recording in the mock (like the engine)', () => {
  const recordOneSecond = async (be: MockBackend) => {
    await be.transportSet({ rec: true, countIn: false });
    await be.transportPlay(0);
    await new Promise(r => setTimeout(r, 300));
    await be.transportStop();
  };
  it('records to the first free track without arming, onto a new track when none has room, and undo removes both', async () => {
    {
      const be = new MockBackend();
      await be.subscribeTelemetry(() => {});
      const p0 = (await be.getState()).project;
      // fill every track where the take goes
      const busy = p0.tracks.map((_, i) => ({ id: 90000 + i, track: i, start: 0, len: 64, offset: 0, kind: 'pat' as const, ref: p0.patterns[0].id, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false }));
      for (const t of p0.tracks) if (t.arm) await be.applyOps([{ op: 'putTrack', track: { ...t, arm: false } }], { label: 'disarm' });
      await be.applyOps([{ op: 'putClips', clips: busy }], { label: 'fill' });
      const n = (await be.getState()).project.tracks.length;
      await recordOneSecond(be);
      const p = (await be.getState()).project;
      expect(p.tracks).toHaveLength(n + 1);
      expect(p.clips.find(c => c.kind === 'audio')?.track).toBe(n);
      await be.undo();
      const u = (await be.getState()).project;
      expect(u.tracks).toHaveLength(n);
      expect(u.clips.some(c => c.kind === 'audio')).toBe(false);
    }
  });
  it('records nothing with Audio unticked; one input kind stays on unless automation captures', async () => {
    const be = new MockBackend();
    expect(await be.transportSet({ recAudio: false })).toMatchObject({ recAudio: false, recNotes: true });
    // automation captures by default, so both input kinds may rest
    expect(await be.transportSet({ recNotes: false })).toMatchObject({ recAudio: false, recNotes: false, recAutomation: true });
    // automation off again is refused while it is the only thing capturing: nothing is lost
    expect(await be.transportSet({ recAutomation: false })).toMatchObject({ recAudio: false, recNotes: false, recAutomation: true });
    // with an input kind back on, the automation filter may rest
    expect(await be.transportSet({ recNotes: true })).toMatchObject({ recAudio: false, recNotes: true });
    expect(await be.transportSet({ recAutomation: false })).toMatchObject({ recAutomation: false, recNotes: true, recAudio: false });
  });
});

describe('lane heights are view state (engine.rs only_track_heights)', () => {
  it('a vertical zoom or a lane resize adds no undo step and survives undoing an older edit', async () => {
    const be = new MockBackend();
    await be.projectNew(true);
    const p0 = (await be.getState()).project, t1 = p0.tracks[1];
    await be.applyOps([{ op: 'putTrack', track: { ...t1, muted: !t1.muted } }]);
    await be.applyOps(p0.tracks.map(t => ({ op: 'putTrack' as const, track: { ...(t.id === t1.id ? { ...t, muted: !t1.muted } : t), h: t.h + 12 } })));
    await be.beginGesture();
    const t0 = (await be.getState()).project.tracks[0];
    await be.applyOps([{ op: 'putTrack', track: { ...t0, h: 140 } }], { transient: true });
    await be.endGesture();
    let s = await be.getState();
    expect(s.project.tracks[0].h).toBe(140);
    expect(s.project.tracks[2].h).toBe(p0.tracks[2].h + 12);
    // one undo: the mute goes back, the lanes stay
    await be.undo();
    s = await be.getState();
    expect(s.project.tracks[1].muted).toBe(t1.muted);
    expect(s.project.tracks[0].h).toBe(140);
    expect(s.project.tracks[2].h).toBe(p0.tracks[2].h + 12);
    expect(s.canUndo).toBe(false);
    await be.redo();
    s = await be.getState();
    expect(s.project.tracks[1].muted).toBe(!t1.muted);
    expect(s.project.tracks[0].h).toBe(140);
  });
  it('a height change together with another change is an ordinary edit', async () => {
    const be = new MockBackend();
    await be.projectNew(true);
    const t0 = (await be.getState()).project.tracks[0];
    await be.applyOps([{ op: 'putTrack', track: { ...t0, h: t0.h + 20, name: 'Renamed' } }]);
    expect((await be.getState()).canUndo).toBe(true);
    await be.undo();
    expect((await be.getState()).project.tracks[0]).toMatchObject({ h: t0.h, name: t0.name });
  });
});

describe('import as an undo step (engine import_audio_with)', () => {
  it('into the audio list it is one step; loaded for an edit that follows it is none, and redo is dropped', async () => {
    const be = new MockBackend();
    await be.projectNew();
    const n = (await be.getState()).project.sources.length;
    await be.importAudio({ paths: ['C:\\loops\\a.wav'] });
    expect((await be.getState()).canUndo).toBe(true);
    await be.undo();
    expect((await be.getState()).project.sources).toHaveLength(n);
    expect((await be.getState()).canRedo).toBe(true);
    // for a sampler channel: no step of its own, and the stale redo (a project without the source) goes
    await be.importAudio({ paths: ['C:\\loops\\b.wav'], step: false });
    const s = await be.getState();
    expect(s.project.sources).toHaveLength(n + 1);
    expect(s.canUndo).toBe(false);
    expect(s.canRedo).toBe(false);    // the channel made from it is the step, and undoing it takes the file out too
    const src = s.project.sources.at(-1)!.id;
    const ch = { ...s.project.channels![0], id: s.project.nextId + 5, name: 'Drop', source: src, insert: null };
    await be.applyOps([{ op: 'putChannel', channel: ch }]);
    await be.undo();
    const u = await be.getState();
    expect(u.project.sources).toHaveLength(n);
    expect(u.project.channels!.some(c => c.name === 'Drop')).toBe(false);
    expect(u.canUndo).toBe(false);
  });
  it('a lane-height gesture reports its state when it ends, though it adds no undo step', async () => {
    const be = new MockBackend();
    await be.projectNew(true);
    const states: number[] = [];
    await be.on('state', s => states.push(s.revision));
    const t0 = (await be.getState()).project.tracks[0];
    await be.beginGesture();
    await be.applyOps([{ op: 'putTrack', track: { ...t0, h: t0.h + 30 } }], { transient: true });
    await be.endGesture();
    await vi.waitFor(() => expect(states.length).toBeGreaterThan(0));
    expect((await be.getState()).canUndo).toBe(false);
  });
});

describe('chords in the mock (app/src/chords_actions.rs)', () => {
  async function setup() {
    const be = new MockBackend();
    await be.projectNew();
    const r = await be.importAudio({ paths: ['C:/loops/song.wav'], track: 0, beat: 4 });
    const c = (await be.getState()).project.clips.find(x => x.id === r.clipIds[0])!;
    // eight bars of the song from its start
    await be.applyOps([{ op: 'putClips', clips: [{ ...c, offset: 0, len: 32 }] }]);
    return { be, clipId: c.id };
  }
  it('needs the model, then reads the clip on its bars, spelled for the key and folded at "simple"', async () => {
    const { be, clipId } = await setup();
    await expect(be.chordsAnalyze(clipId)).rejects.toThrow(/^CHORD_MODEL_MISSING:/);
    await expect(be.chordsToPattern({ clipId })).rejects.toThrow(/^CHORD_MODEL_MISSING:/);
    const seen: number[] = [];
    await be.on('model-progress', p => { if (p.id === 'chordmini') seen.push(p.done); });
    const m = await be.chordsModelInstall();
    expect(m.installed).toBe(true);
    expect(seen.at(-1)).toBe(m.bytes);
    const a = await be.chordsAnalyze(clipId);
    expect(a.flats).toBe(true);
    expect(a.segments.slice(0, 4).map(s => s.name)).toEqual(['Cm7', 'Abmaj7', 'Eb', 'Bb7']);
    expect(a.segments[0].start).toBe(4);
    expect(a.segments.every(s => s.start >= a.start && s.end <= a.end)).toBe(true);
    // two repeats of the verse with a misheard bar: too little to tell a loop
    expect(a.loops).toEqual([]);
    const simple = await be.chordsAnalyze(clipId, 'simple');
    expect(simple.segments.slice(0, 4).map(s => s.name)).toEqual(['Cm', 'Ab', 'Eb', 'Bb']);
  });
  it('installs the structure model independently and labels the mock song loops', async () => {
    const { be, clipId } = await setup();
    await expect(be.chordsAnalyze(clipId, 'full', true)).rejects.toThrow(/^STRUCTURE_MODEL_MISSING:/);
    expect(await be.structureModelStatus()).toMatchObject({ id: 'allin1', installed: false });
    const steps: number[] = [];
    await be.on('model-progress', event => { if (event.id === 'allin1') steps.push(event.done); });
    const status = await be.structureModelInstall();
    expect(status.installed).toBe(true);
    expect(steps).toEqual(Array.from({ length: 11 }, (_, i) => Math.round(i * status.bytes / 10)));
    await expect(be.chordsAnalyze(clipId, 'full', true)).rejects.toThrow(/^CHORD_MODEL_MISSING:/);
    await be.chordsModelInstall();
    await expect(be.chordsAnalyze(clipId, 'full', true)).rejects.toThrow(/^STEM_MODEL_MISSING:/);
    await be.stemsModelInstall();
    const clip = (await be.getState()).project.clips.find(x => x.id === clipId)!;
    await be.applyOps([{ op: 'putClips', clips: [{ ...clip, start: 5, len: 128 }] }]);
    const baseline = await be.chordsAnalyze(clipId);
    expect(baseline.structure).toBeUndefined();
    expect(baseline.loops.every(loop => loop.name === undefined)).toBe(true);
    const result = await be.chordsAnalyze(clipId, 'full', true);
    expect(result.structure?.downbeats.slice(0, 3)).toEqual([5, 9, 13]);
    expect(result.structure?.sections.map(({ start, end, label }) => [start, end, label])).toEqual([
      [5, 69, 'verse'], [69, 101, 'chorus'], [101, 133, 'verse'],
    ]);
    expect(result.loops.map(loop => loop.name)).toEqual(['Verse', 'Chorus']);
  });
  it('cancels the structure download and allows retry', async () => {
    const { be } = await setup();
    const install = be.structureModelInstall();
    const cancelled = expect(install).rejects.toThrow(/^cancelled$/);
    await be.structureCancel();
    await cancelled;
    expect((await be.structureModelStatus()).installed).toBe(false);
    expect((await be.structureModelInstall()).installed).toBe(true);
  });
  it('keeps the structure model unavailable when its download fails offline', async () => {
    const { be } = await setup();
    be.stemsOffline = true;
    let receive!: (error: string | undefined) => void;
    const failure = new Promise<string | undefined>(resolve => { receive = resolve; });
    await be.on('model-progress', event => { if (event.id === 'allin1') receive(event.error); });
    await expect(be.structureModelInstall()).rejects.toThrow(/offline/);
    expect(await failure).toBe('download failed: offline');
    expect((await be.structureModelStatus()).installed).toBe(false);
  });
  it('writes a loop once, its clip repeating it under the stretch where it plays', async () => {
    const { be, clipId } = await setup();
    await be.chordsModelInstall();
    // the song's first 16 bars: four verses, two of their bars misheard
    const c = (await be.getState()).project.clips.find(x => x.id === clipId)!;
    await be.applyOps([{ op: 'putClips', clips: [{ ...c, len: 64 }] }]);
    const a = await be.chordsAnalyze(clipId);
    expect(a.loops.map(l => l.chords.map(x => x.name))).toEqual([['Cm7', 'Abmaj7', 'Eb', 'Bb7']]);
    expect(a.loops[0]).toMatchObject({ start: 4, len: 16, bars: 4, repeats: 4, spans: [[4, 68]] });
    const r = await be.chordsToPattern({ clipId, loop: 0 });
    expect(r).toMatchObject({ newChannel: true, chords: 4, start: 4 });
    const p = (await be.getState()).project;
    expect(p.patterns.find(x => x.id === r.patternId)!.len).toBe(16);
    expect(p.clips.find(x => x.id === r.clipId)).toMatchObject({ start: 4, len: 64 });
    await expect(be.chordsToPattern({ clipId, loop: 5 })).rejects.toThrow(/no loop 5/);
  });
  it('writes the picked chords to a new pattern on a new piano in one undo step', async () => {
    const { be, clipId } = await setup();
    await be.chordsModelInstall();
    const before = structuredClone((await be.getState()).project);
    const r = await be.chordsToPattern({ clipId, from: 8, to: 16 });
    expect(r).toMatchObject({ newChannel: true, chords: 2, start: 8 });
    const p = (await be.getState()).project;
    const pat = p.patterns.find(x => x.id === r.patternId)!;
    expect(pat.name).toBe('Chords – song');
    expect(pat.len).toBe(8);
    // Abmaj7 (bass + 4) then Eb (bass + 3), bass notes Ab and Eb
    expect(pat.notes).toHaveLength(9);
    expect(pat.notes.filter(n => n.step === 0).map(n => n.p! % 12)).toContain(8);
    expect(Math.min(...pat.notes.filter(n => n.step === 16).map(n => n.p!)) % 12).toBe(3);
    expect(p.channels!.find(c => c.id === r.channelId)).toMatchObject({ kind: 'keys' });
    const pc = p.clips.find(c => c.id === r.clipId)!;
    expect(pc).toMatchObject({ kind: 'pat', ref: r.patternId, start: 8, len: 8 });
    expect(pc.track).not.toBe(0);
    await be.undo();
    const after = (await be.getState()).project;
    expect(after.patterns).toEqual(before.patterns);
    expect(after.channels).toEqual(before.channels);
    expect(after.clips).toEqual(before.clips);
    // onto an existing channel; a second pattern gets its own name; a range with no chord is refused
    await be.redo();
    const r2 = await be.chordsToPattern({ clipId, channel: r.channelId, detail: 'simple' });
    expect(r2.newChannel).toBe(false);
    expect((await be.getState()).project.patterns.some(x => x.name === 'Chords – song 2')).toBe(true);
    await expect(be.chordsToPattern({ clipId, channel: 99999 })).rejects.toThrow(/no channel/);
  });
});


describe('project templates in the mock', () => {
  it('saves under a name, lists sorted, reopens as an unnamed project and replaces by name', async () => {
    const be = new MockBackend();
    await be.applyOps([{ op: 'setBpm', bpm: 96 }]);
    await be.templateSave('My Beat');
    await be.applyOps([{ op: 'setBpm', bpm: 140 }]);
    await be.templateSave('my beat'); // any casing replaces, it never duplicates
    const rows = await be.templateList();
    expect(rows.map(r => r.name)).toEqual(['My Beat']); // the first name wins; only the content is replaced
    expect(rows[0].bpm).toBe(140);
    // a fresh open becomes an unnamed project with the template's content
    await be.templateOpen('My Beat');
    const st = await be.getState();
    expect(st.project.bpm).toBe(140);
    expect(st.path).toBeNull();
    expect(st.dirty).toBe(true);
    await expect(be.templateOpen('Missing')).rejects.toThrow(/no template/);
    await expect(be.templateSave('   ')).rejects.toThrow(/empty/);
    await expect(be.templateSave('///:?')).rejects.toThrow(/empty/);
  });
});


describe('export and template guards in the mock', () => {
  const opts = { useLoop: false, tail: 2, sampleRate: 48000 };
  it('treats an omitted format as WAV, and rejects 32-bit FLAC and stale revisions like the engine', async () => {
    const be = new MockBackend();
    // a WAV request may omit `format` (the type allows it): wrap tail works, nothing throws
    const wav = await be.exportAudio({ ...opts, wrapTail: true });
    if (wav.cancelled) throw new Error('cancelled');
    expect(wav.out.endsWith('.wav')).toBe(true);
    // FLAC refuses 32-bit (the engine errors before writing anything)
    await expect(be.exportAudio({ ...opts, format: 'flac', wavBits: 32 })).rejects.toThrow(/16 or 24/);
    const flac = await be.exportAudio({ ...opts, format: 'flac', wavBits: 24 });
    if (flac.cancelled) throw new Error('cancelled');
    expect(flac.out.endsWith('.flac')).toBe(true);
  });
  it('reports an automatic tail like the engine, and refuses it together with a wrapped one', async () => {
    const be = new MockBackend();
    const r = await be.exportAudio({ ...opts, autoTail: true, format: 'mp3' });
    if (r.cancelled) throw new Error('cancelled');
    // the mock renders no effects: nothing rings on, so the tail is empty and not limited
    expect([r.tail, r.autoTail, r.tailLimited]).toEqual([0, true, false]);
    const fixed = await be.exportAudio({ ...opts, format: 'mp3' });
    if (fixed.cancelled) throw new Error('cancelled');
    expect([fixed.tail, fixed.autoTail]).toEqual([2, undefined]);
    await expect(be.exportAudio({ ...opts, autoTail: true, wrapTail: true })).rejects.toThrow(/exclude/);
  });
  it('refuses a template open whose revision the user has not approved, and emits the dirty state', async () => {
    const be = new MockBackend();
    await be.templateSave('Guarded');
    await be.applyOps([{ op: 'setBpm', bpm: 150 }]); // an edit lands after the user approved
    const st = await be.getState();
    const approved = st.revision - 1;
    await expect(be.templateOpen('Guarded', approved)).rejects.toThrow(/changed/);
    // the approved revision opens, and the state event carries the unsaved project
    let seen: { dirty: boolean } | null = null;
    await be.on('state', s => { const dto = s as { dirty: boolean }; seen = { dirty: dto.dirty }; });
    await be.templateOpen('Guarded', st.revision);
    await new Promise(r => setTimeout(r, 0)); // emit delivers on the next macrotask
    expect(seen!.dirty).toBe(true);
  });
});

describe('waveform detail tiles (sourceWaveTile) in the mock', () => {
  it('level 0 is the overview; finer levels add up to it and end with the sound, like the engine', async () => {
    const be = new MockBackend();
    const id = (await be.getState()).project.sources[0].id;
    const pk = await be.sourcePeaks(id), n = pk.length / 2;
    expect(Array.from(await be.sourceWaveTile(id, false, false, 0, 0))).toEqual(Array.from(pk.subarray(0, Math.min(n, 1024) * 2)));
    const t = await be.sourceWaveTile(id, false, false, 4, 0);
    expect(t.length).toBe(Math.min(1024, n * 16) * 2);
    for (let i = 0; i < 8; i++) {
      let mn = 0, mx = 0;
      for (let j = i * 16; j < (i + 1) * 16; j++) { mn = Math.min(mn, t[2 * j]); mx = Math.max(mx, t[2 * j + 1]); }
      expect([mn, mx]).toEqual([pk[2 * i], pk[2 * i + 1]]);
    }
    expect((await be.sourceWaveTile(id, false, false, 4, Math.ceil(n * 16 / 1024))).length).toBe(0);
  });
});

// the same cases as crates/engine/tests/clip_sampler.rs
describe('sampler from a clip in the mock', () => {
  async function setup() {
    const be = new MockBackend();
    await be.projectNew();
    await be.applyOps([{ op: 'setBpm', bpm: 120 }]);
    const r = await be.importAudio({ paths: ['C:\loops\guitar.wav'], track: 0, beat: 0 });
    const p = (await be.getState()).project;
    const a = p.clips.find(c => c.id === r.clipIds[0])!;
    const dur = p.sources.find(s => s.id === a.ref)!.dur;
    return { be, a, dur };
  }
  /** What the app does: the prepared sound, then the channel as the undo step. */
  async function make(be: MockBackend, clipId: number, index?: number) {
    const r = await be.clipSample(clipId);
    const channelId = (await be.getState()).project.nextId;
    const channel = { id: channelId, name: r.name, color: r.color, kind: 'sample', source: r.sourceId, sampler: r.sampler, vol: r.vol, pan: r.pan, mute: false, solo: false, insert: null, root: r.root } as Channel;
    await be.applyOps([{ op: 'putChannel', channel, ...(index != null ? { index } : {}) }]);
    return { ...r, channelId };
  }
  // a sampler channel (the union's sample member), as the tests read its `sampler`
  const chan = async (be: MockBackend, id: number) => (await be.getState()).project.channels!.find(c => c.id === id)! as Extract<Channel, { kind: 'sample' }>;

  it('plays the trimmed part of the file, at the index it was dropped, in one undo step', async () => {
    const { be, a, dur } = await setup();
    const beats = dur * 2; // 120 BPM
    await be.applyOps([{ op: 'putClips', clips: [{ ...a, start: 10, offset: beats / 4, len: beats / 2, fadeIn: 0.05, root: 57 }] }]);
    const before = structuredClone((await be.getState()).project);
    const r = await make(be, a.id, 0);
    expect(r.rendered).toBe(false);
    const c = await chan(be, r.channelId);
    expect((await be.getState()).project.channels![0].id).toBe(r.channelId);
    expect(c).toMatchObject({ kind: 'sample', source: a.ref, root: 57 });
    expect(c.sampler!.start).toBeCloseTo(0.25);
    expect(c.sampler!.end).toBeCloseTo(0.75);
    expect(c.sampler!.fadeInMs).toBeCloseTo(50);
    await be.undo();
    expect((await be.getState()).project).toEqual(before);
  });
  it('mirrors a reversed clip and turns a turntable stretch into pitch', async () => {
    const { be, a, dur } = await setup();
    const beats = dur * 2;
    await be.applyOps([{ op: 'putClips', clips: [{ ...a, offset: beats / 2, len: beats / 4, rev: true }] }]);
    let c = await chan(be, (await make(be, a.id)).channelId);
    expect([c.sampler!.start, c.sampler!.end, c.sampler!.reverse]).toEqual([expect.closeTo(0.25), expect.closeTo(0.5), true]);
    await be.applyOps([{ op: 'putClips', clips: [{ ...a, stretch: 2, resample: true, len: beats * 2 }] }]);
    c = await chan(be, (await make(be, a.id)).channelId);
    expect(c.sampler!.semi).toBe(-12);
  });
  it('renders a pitch-keeping stretch into a new source of the clip length', async () => {
    const { be, a } = await setup();
    await be.applyOps([{ op: 'putClips', clips: [{ ...a, stretch: 1.5, len: 6 }] }]);
    const r = await make(be, a.id);
    expect(r.rendered).toBe(true);
    const p = (await be.getState()).project;
    expect(p.sources.find(s => s.id === r.sourceId)!.dur).toBeCloseTo(3);
    expect((await chan(be, r.channelId)).sampler).toMatchObject({ start: 0, end: 1, semi: 0 });
    // one undo takes the channel and the rendered source
    await be.undo();
    const q = (await be.getState()).project;
    expect(q.sources.some(s => s.id === r.sourceId) || q.channels!.some(c => c.id === r.channelId)).toBe(false);
  });
  it('refuses a pattern clip or a missing one', async () => {
    const { be } = await setup();
    await expect(be.clipSample(999_999)).rejects.toThrow(/no such clip/);
  });
  it("plays at the clip's gain and pan, rendering gain past the fader's top", async () => {
    const { be, a } = await setup();
    await be.applyOps([{ op: 'putClips', clips: [{ ...a, gain: -6, pan: -0.5 }] }]);
    let r = await make(be, a.id);
    let c = (await be.getState()).project.channels!.find(x => x.id === r.channelId)!;
    expect(r.rendered).toBe(false);
    expect(20 * Math.log10(2 * c.vol ** 3)).toBeCloseTo(-6, 2);
    expect(c.pan).toBe(-0.5);
    await be.applyOps([{ op: 'putClips', clips: [{ ...a, gain: 12, pan: 0 }] }]);
    r = await make(be, a.id);
    c = (await be.getState()).project.channels!.find(x => x.id === r.channelId)!;
    expect([r.rendered, c.vol]).toEqual([true, 1]);
  });
  it('plays a clip with an empty pitch edit from its file, as the engine does', async () => {
    const { be, a } = await setup();
    await be.applyOps([{ op: 'putClips', clips: [{ ...a, tune: { notes: [] } }] }]);
    expect((await make(be, a.id)).rendered).toBe(false);
  });
});

describe('clean up recording in the mock', () => {
  it('analyzes an audio clip, previews original and cleaned, applies a new source, and undoes in one step', async () => {
    const be = new MockBackend();
    await be.projectNew();
    await be.importAudio({ paths: ['C:\\\\takes\\\\vocal-take.wav'], track: 0, beat: 0 });
    const before = structuredClone((await be.getState()).project);
    const clip = before.clips.find(c => c.kind === 'audio')!;
    const a = await be.cleanupAnalyze(clip.id);
    expect(a.clipId).toBe(clip.id);
    expect(a.hum).not.toBeNull();
    expect(a.suggested.amount).toBeCloseTo(0.5);

    const origPreview = await be.cleanupPreview(clip.id, a.suggested, 'original');
    expect(origPreview.cancelled).toBe(false);
    const cleanPreview = await be.cleanupPreview(clip.id, a.suggested, 'cleaned');
    expect(cleanPreview.cancelled).toBe(false);

    const res = await be.cleanupApply(clip.id, a.suggested);
    expect('sourceId' in res).toBe(true);
    if (!('sourceId' in res)) return;
    const after = (await be.getState()).project;
    expect(after.clips.find(c => c.id === clip.id)!.ref).toBe(res.sourceId);
    expect(after.sources.find(s => s.id === res.sourceId)!.name).toContain('Clean');

    await be.undo();
    expect((await be.getState()).project).toEqual(before);
  });

  it('requires installing the DeepFilterNet3 model before speech denoising', async () => {
    const be = new MockBackend();
    await be.projectNew();
    await be.importAudio({ paths: ['C:\\\\takes\\\\podcast-mic.wav'], track: 0, beat: 0 });
    const clip = (await be.getState()).project.clips.find(c => c.kind === 'audio')!;
    expect((await be.cleanupModelStatus()).installed).toBe(false);
    const speechSettings = { amount: 0.5, declick: true, dehum: true, denoise: true, kind: 'speech' as const };
    await expect(be.cleanupPreview(clip.id, speechSettings, 'cleaned')).rejects.toThrow(/not installed/);
    const installed = await be.cleanupModelInstall();
    expect('installed' in installed && installed.installed).toBe(true);
    const preview = await be.cleanupPreview(clip.id, speechSettings, 'cleaned');
    expect(preview.cancelled).toBe(false);
  });
});

it('isolates transient clips and pattern length changes, including rejected frames and undo', async () => {
  const be = new MockBackend();
  try {
    await be.projectOpen();
    const before = (await be.getState()).project;
    const c = before.clips.find(x => x.kind === 'pat')!;
    const p = before.patterns.find(x => x.id === c.ref)!;
    const moved = { ...c, start: 100, offset: 0, len: p.len };
    await be.beginGesture('edit');
    await be.applyOps([{ op: 'putClips', clips: [moved] }], { transient: true });
    const movedState = await be.getState();
    await expect(be.applyOps([{ op: 'putClips', clips: [{ ...moved, start: 120 }, { ...moved, len: -1 }] }], { transient: true })).rejects.toThrow();
    expect((await be.getState()).project).toEqual(movedState.project);
    const longer = { ...p, minLen: p.len + 4 };
    await be.applyOps([{ op: 'putPattern', pattern: longer }], { transient: true });
    const edited = await be.getState();
    expect(edited.project.clips.find(x => x.id === c.id)!.len).toBeGreaterThan(p.len);
    await be.applyOps([{ op: 'putPattern', pattern: longer }], { transient: true });
    expect((await be.getState()).revision).toBe(edited.revision);
    await be.endGesture();
    await be.undo();
    expect((await be.getState()).project).toEqual(before);
    await be.redo();
    expect((await be.getState()).project).toEqual(edited.project);
  } finally { be.dispose(); }
});
