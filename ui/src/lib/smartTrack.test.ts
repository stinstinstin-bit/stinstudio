import { describe, expect, it } from 'vitest';
import { VOL_UNITY, type Channel, type Clip, type Insert, type Op, type Pattern, type Project, type Source, type Track } from '../api/types';
import { isInRolePalette } from './color';
import { isDefaultTrackName, planSmartTracks } from './smartTrack';

const mkTrack = (id: number, name: string, insert = 0, extra: Partial<Track> = {}): Track => ({
  id, name, color: '#8b93a1', muted: false, solo: false, arm: false, vol: VOL_UNITY, h: 56, insert, ...extra,
});
const mkInsert = (id: number, name: string, color = '#8b93a1'): Insert => ({
  id, name, color, vol: VOL_UNITY, pan: 0, muted: false, solo: false, fx: [],
});
const mkChan = (id: number, name: string, insert: number | null = null, color = '#4f8ef7'): Channel => ({
  id, name, color, kind: 'synth', synth: { preset: null, params: {} }, vol: VOL_UNITY, pan: 0, mute: false, solo: false, insert, root: 60,
});
const mkPat = (id: number, name: string, ch: number, color = '#4f8ef7'): Pattern => ({
  id, name, color, len: 4, notes: [{ ch, step: 0, len: 1 }],
});
const mkSource = (id: number, name: string, path = '/tmp/a.wav', color = '#4f8ef7'): Source => ({
  id, name, color, path, dur: 2, sr: 44100, ch: 2, peakDb: -3,
});
const mkClip = (id: number, track: number, kind: Clip['kind'], ref: number, extra: Partial<Clip> = {}): Clip => ({
  id, track, start: 0, len: 4, offset: 0, kind, ref, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false, ...extra,
});

function baseProject(patch: Partial<Project>): Project {
  return {
    version: 9, bpm: 120, nextId: 100, loop: null,
    tracks: [], inserts: [mkInsert(0, 'Master')], patterns: [], sources: [], clips: [], channels: [],
    ...patch,
  };
}

describe('isDefaultTrackName', () => {
  it('recognises default numbered track names and blank names', () => {
    expect(isDefaultTrackName('Track 1')).toBe(true);
    expect(isDefaultTrackName('Ścieżka 12')).toBe(true);
    expect(isDefaultTrackName('   ')).toBe(true);
    expect(isDefaultTrackName('Lead Vocal')).toBe(false);
  });
});

describe('planSmartTracks', () => {
  it('infers name, icon and semantic role colour and syncs unambiguous linked insert, channel and pattern', () => {
    const p = baseProject({
      tracks: [mkTrack(1, 'Track 1', 10)],
      inserts: [mkInsert(0, 'Master'), mkInsert(10, 'Insert 1')],
      channels: [mkChan(20, '808 Bass', 10)],
      patterns: [mkPat(30, 'Pattern 1', 20)],
      clips: [mkClip(40, 0, 'pat', 30)],
    });
    const plan = planSmartTracks(p);
    expect(plan.tracks).toBe(1);
    expect(plan.inserts).toBe(1);
    expect(plan.channels).toBe(1);
    expect(plan.patterns).toBe(1);

    const trOp = plan.ops.find(o => o.op === 'putTrack');
    expect(trOp && trOp.op === 'putTrack' && trOp.track.name).toBe('808 Bass');
    expect(trOp && trOp.op === 'putTrack' && trOp.track.icon).toBe('bass');
    const col = trOp && trOp.op === 'putTrack' ? trOp.track.color : '';
    expect(isInRolePalette('bass', col)).toBe(true);

    const insOp = plan.ops.find(o => o.op === 'putInsert');
    expect(insOp && insOp.op === 'putInsert' && insOp.insert.name).toBe('808 Bass');
    expect(insOp && insOp.op === 'putInsert' && insOp.insert.color).toBe(col);

    const chOp = plan.ops.find(o => o.op === 'putChannel');
    expect(chOp && chOp.op === 'putChannel' && chOp.channel.color).toBe(col);

    const ptOp = plan.ops.find(o => o.op === 'putPattern');
    expect(ptOp && ptOp.op === 'putPattern' && ptOp.pattern.color).toBe(col);
  });

  it('preserves manual track and insert names while still syncing icon and role colour', () => {
    const p = baseProject({
      tracks: [mkTrack(1, 'Main Hook Vox', 10)],
      inserts: [mkInsert(0, 'Master'), mkInsert(10, 'Vocal Chain')],
      sources: [mkSource(50, 'Take 1')],
      clips: [mkClip(40, 0, 'audio', 50)],
    });
    const plan = planSmartTracks(p);
    const trOp = plan.ops.find(o => o.op === 'putTrack');
    expect(trOp && trOp.op === 'putTrack' && trOp.track.name).toBe('Main Hook Vox');
    expect(trOp && trOp.op === 'putTrack' && trOp.track.icon).toBe('vocal');
    expect(isInRolePalette('vocal', trOp && trOp.op === 'putTrack' ? trOp.track.color : '')).toBe(true);

    const insOp = plan.ops.find(o => o.op === 'putInsert');
    expect(insOp && insOp.op === 'putInsert' && insOp.insert.name).toBe('Vocal Chain');
  });

  it('never touches Master, shared mixer inserts, or shared sources/patterns', () => {
    const p = baseProject({
      tracks: [mkTrack(1, 'Track 1', 10), mkTrack(2, 'Track 2', 10)],
      inserts: [mkInsert(0, 'Master'), mkInsert(10, 'Insert 1')],
      sources: [mkSource(50, 'Kick Loop')],
      clips: [mkClip(40, 0, 'audio', 50), mkClip(41, 1, 'audio', 50)],
    });
    const plan = planSmartTracks(p);
    expect(plan.tracks).toBe(2);
    expect(plan.inserts).toBe(0);
    expect(plan.sources).toBe(0);
    // Sibling drum tracks share the drums' one color.
    const trOps = plan.ops.filter((o): o is Extract<Op, { op: 'putTrack' }> => o.op === 'putTrack');
    expect(isInRolePalette('drums', trOps[0].track.color)).toBe(true);
    expect(isInRolePalette('drums', trOps[1].track.color)).toBe(true);
    expect(trOps[0].track.color).toBe(trOps[1].track.color);
  });

  it('never touches inserts that receive incoming mixer sends (shared buses)', () => {
    const bus: Insert = { ...mkInsert(10, 'Insert 1'), color: '#8b93a1' };
    const drumsIns: Insert = { ...mkInsert(11, 'Drums'), sends: [{ to: 10, gain: 0.8 }] };
    const p = baseProject({
      tracks: [mkTrack(1, 'Lead Vocal', 10)],
      inserts: [mkInsert(0, 'Master'), bus, drumsIns],
      sources: [mkSource(50, 'Vocal Take')],
      clips: [mkClip(40, 0, 'audio', 50)],
    });
    const plan = planSmartTracks(p);
    expect(plan.tracks).toBe(1);
    expect(plan.inserts).toBe(0);
  });

  it('skips completely empty tracks with no inferrable role', () => {
    const p = baseProject({ tracks: [mkTrack(1, 'Track 1', 0)] });
    const plan = planSmartTracks(p);
    expect(plan.ops).toHaveLength(0);
  });
});
