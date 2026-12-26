import { describe, expect, it } from 'vitest';
import { VOL_UNITY, type Channel, type Clip, type Pattern, type Project, type Track } from '../api/types';
import { applyAll } from './applyOps';
import { isInRolePalette } from './color';
import { planSplitByChannel } from './splitPattern';

const mkTrack = (id: number, name: string, insert = 0): Track => ({
  id, name, color: '#8b93a1', muted: false, solo: false, arm: false, vol: VOL_UNITY, h: 56, insert,
});
const mkChan = (id: number, name: string, color = '#4f8ef7'): Channel => ({
  id, name, color, kind: 'synth', synth: { preset: null, params: {} }, vol: VOL_UNITY, pan: 0, mute: false, solo: false, insert: null, root: 60,
});
const mkClip = (id: number, track: number, kind: Clip['kind'], ref: number, start = 0, len = 4): Clip => ({
  id, track, start, len, offset: 0, kind, ref, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false,
});

function makeProject(tracks: Track[], channels: Channel[], patterns: Pattern[], clips: Clip[]): Project {
  return {
    version: 9, bpm: 120, nextId: 500, loop: null,
    tracks,
    inserts: [{ id: 0, name: 'Master', color: '#8b93a1', vol: VOL_UNITY, pan: 0, muted: false, solo: false, fx: [] }],
    patterns,
    sources: [{ id: 90, name: 'Vocal Take', color: '#e05a8a', path: '/tmp/v.wav', dur: 4, sr: 44100, ch: 1, peakDb: -2 }],
    clips,
    channels,
  };
}

describe('planSplitByChannel', () => {
  it('inserts new tracks instead of overlapping occupied lanes below', () => {
    const chKick = mkChan(10, 'Kick');
    const chSnare = mkChan(11, 'Snare');
    const chBass = mkChan(12, '808 Bass');
    const beat: Pattern = {
      id: 1, name: 'Beat', color: '#4f8ef7', len: 4,
      notes: [
        { ch: 10, step: 0, len: 1 },
        { ch: 11, step: 4, len: 1 },
        { ch: 12, step: 8, len: 2 },
      ],
    };
    const p = makeProject(
      [mkTrack(101, 'Track 1'), mkTrack(102, 'Vocals', 0), mkTrack(103, 'Guitar', 0)],
      [chKick, chSnare, chBass],
      [beat],
      [
        mkClip(201, 0, 'pat', 1, 0, 8),
        mkClip(202, 1, 'audio', 90, 0, 8),
        mkClip(203, 2, 'audio', 90, 4, 4),
      ],
    );

    p.automations = [{ id: 401, name: 'Vocals', color: '#888', target: { kind: 'trackVol', id: 102 }, points: [] }];
    const before = structuredClone(p);
    let nextId = 500;
    const plan = planSplitByChannel(p, beat, () => nextId++);
    expect(plan).not.toBeNull();
    expect(p).toEqual(before);
    const after = applyAll(p, plan!.ops);
    expect(after.automations?.[0].target).toEqual({ kind: 'trackVol', id: after.tracks[3].id });

    // 3 original tracks + 2 inserted = 5 tracks
    expect(after.tracks).toHaveLength(5);
    expect(after.tracks.map(t => t.name)).toEqual(['Kick', 'Snare', '808 Bass', 'Vocals', 'Guitar']);

    // Existing audio clips shifted cleanly to tracks 3 and 4 with zero overlap
    const audioClips = after.clips.filter(c => c.kind === 'audio').sort((a, b) => a.id - b.id);
    expect(audioClips.map(c => c.track)).toEqual([3, 4]);

    // Split pattern clips occupy tracks 0, 1, 2
    const patClips = after.clips.filter(c => c.kind === 'pat').sort((a, b) => a.track - b.track);
    expect(patClips.map(c => c.track)).toEqual([0, 1, 2]);

    // Semantic colours and icons applied to destination tracks
    expect(after.tracks[0].icon).toBe('drums');
    expect(after.tracks[1].icon).toBe('drums');
    expect(after.tracks[2].icon).toBe('bass');
    expect(isInRolePalette('drums', after.tracks[0].color)).toBe(true);
    expect(isInRolePalette('drums', after.tracks[1].color)).toBe(true);
    expect(after.tracks[0].color).not.toBe(after.tracks[1].color);
    expect(isInRolePalette('bass', after.tracks[2].color)).toBe(true);
  });

  it('gives each new pattern its channel\'s controller lanes', () => {
    const beat: Pattern = {
      id: 1, name: 'Beat', color: '#4f8ef7', len: 4,
      notes: [{ ch: 10, step: 0, len: 1 }, { ch: 12, step: 8, len: 2 }],
      cc: [{ ch: 12, cc: 74, points: [{ t: 0, v: 0.25 }, { t: 2, v: 1 }] }, { ch: 10, cc: 1, points: [{ t: 1, v: 0.5 }] }],
    };
    const p = makeProject([mkTrack(101, 'Track 1')], [mkChan(10, 'Kick'), mkChan(12, '808 Bass')], [beat], [mkClip(201, 0, 'pat', 1, 0, 4)]);
    let nextId = 500;
    const after = applyAll(p, planSplitByChannel(p, beat, () => nextId++)!.ops);
    const of = (ch: number) => after.patterns.find(x => x.notes.length && x.notes.every(n => n.ch === ch) && x.id !== 1)!;
    expect(of(12).cc).toEqual([{ ch: 12, cc: 74, points: [{ t: 0, v: 0.25 }, { t: 2, v: 1 }] }]);
    expect(of(10).cc).toEqual([{ ch: 10, cc: 1, points: [{ t: 1, v: 0.5 }] }]);
  });

  it('reuses completely empty default tracks below without bloating track count', () => {
    const chKick = mkChan(10, 'Kick');
    const chSnare = mkChan(11, 'Snare');
    const beat: Pattern = {
      id: 1, name: 'Beat', color: '#4f8ef7', len: 4,
      notes: [{ ch: 10, step: 0, len: 1 }, { ch: 11, step: 4, len: 1 }],
    };
    const p = makeProject(
      [mkTrack(101, 'Track 1'), mkTrack(102, 'Track 2'), mkTrack(103, 'Track 3')],
      [chKick, chSnare],
      [beat],
      [mkClip(201, 0, 'pat', 1, 0, 4)],
    );

    let nextId = 500;
    const plan = planSplitByChannel(p, beat, () => nextId++);
    const after = applyAll(p, plan!.ops);

    expect(after.tracks).toHaveLength(3);
    expect(after.tracks[0].name).toBe('Kick');
    expect(after.tracks[1].name).toBe('Snare');
    expect(after.tracks[2].name).toBe('Track 3');
  });

  it('preserves unrelated occupied tracks when splitting a pattern placed on multiple tracks', () => {
    const chKick = mkChan(10, 'Kick');
    const chSnare = mkChan(11, 'Snare');
    const beat: Pattern = {
      id: 1, name: 'Beat', color: '#4f8ef7', len: 4,
      notes: [{ ch: 10, step: 0, len: 1 }, { ch: 11, step: 4, len: 1 }],
    };
    const middleTrack: Track = { ...mkTrack(102, 'Lead Synth', 7), vol: 0.65, color: '#9c72e8' };
    const p = makeProject(
      [mkTrack(101, 'Track 1'), middleTrack, mkTrack(103, 'Track 3')],
      [chKick, chSnare],
      [beat],
      [
        mkClip(201, 0, 'pat', 1, 0, 4),
        mkClip(202, 1, 'audio', 90, 0, 4),
        mkClip(203, 2, 'pat', 1, 8, 4),
      ],
    );
    p.inserts.push({ id: 7, name: 'Lead Bus', color: '#9c72e8', vol: VOL_UNITY, pan: 0, muted: false, solo: false, fx: [] });

    let nextId = 500;
    const plan = planSplitByChannel(p, beat, () => nextId++);
    const after = applyAll(p, plan!.ops);

    // Track 0 -> Kick, inserted track 1 -> Snare, shifted middleTrack at index 2 untouched,
    // shifted track 3 -> Kick, appended track 4 -> Snare.
    expect(after.tracks.map(t => t.name)).toEqual(['Kick', 'Snare', 'Lead Synth', 'Kick', 'Snare']);
    expect(after.tracks[2].insert).toBe(7);
    expect(after.tracks[2].vol).toBe(0.65);
    expect(after.tracks[2].color).toBe('#9c72e8');
    expect(after.clips.find(c => c.kind === 'audio')?.track).toBe(2);
  });
});
