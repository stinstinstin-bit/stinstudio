// Scale and Chord: the panel's helpers agree with the engine's (chanfunc.rs `snap_key`, model.rs `ChanFunc::check`).
import { describe, expect, it, vi } from 'vitest';
import { chanFuncDefault, type Channel, type ChanFunc } from '../api/types';
import { MockBackend } from '../api/mock';
import { CHORD_PRESETS, chordFx, chordFxDefault, chordPresetOf, freeSemi, keysPickSounds, presetChord, scaleFxDefault, snapKey, usedNotes } from './noteFx';
import { chanFuncError } from './pattern';

const withFx = (f: Partial<ChanFunc>): ChanFunc => ({ ...chanFuncDefault(), ...f });

describe('Scale and Chord', () => {
  it('moves keys into the scale like the engine', () => {
    const at = (mode: 'nearest' | 'up' | 'down') => [60, 62, 64, 66].map(k => snapKey(0, 2, mode, k));
    expect(at('nearest')).toEqual([60, 62, 63, 65]);
    expect(at('up')).toEqual([60, 62, 65, 67]);
    expect(at('down')).toEqual([60, 62, 63, 65]);
    expect(snapKey(1, 1, 'up', 127)).toBe(126);
  });
  it('every preset is a chord the engine takes, and is recognized', () => {
    for (const p of CHORD_PRESETS) {
      expect(chanFuncError(withFx({ stinChord: presetChord(p.id) }))).toBeNull();
      expect(chordPresetOf(presetChord(p.id))).toBe(p.id);
    }
    expect(chordPresetOf(chordFxDefault())).toBe('min7');
    expect(chordPresetOf(chordFx(true, [{ semi: 1, vel: 1 }]))).toBeNull();
  });
  it('a note never lands on the played key or on another note', () => {
    const c = chordFx(true, [{ semi: 3, vel: 1 }, { semi: 7, vel: 1 }]);
    expect(freeSemi(c, 0, 7)).toBe(8);
    expect(freeSemi(c, 0, 0)).toBe(-1);
    expect(freeSemi(c, 1, 36)).toBe(36);
    expect(usedNotes(c)).toHaveLength(2);
  });
  it('refuses what the engine refuses', () => {
    expect(chanFuncError(withFx({ stinChord: chordFx(true, [{ semi: 3, vel: 1 }, { semi: 3, vel: 1 }]) }))).toMatch(/chord/);
    expect(chanFuncError(withFx({ stinScale: { ...scaleFxDefault(), key: 12 } }))).toMatch(/scale/);
    expect(chanFuncError(withFx({ stinScale: scaleFxDefault(), stinChord: chordFxDefault() }))).toBeNull();
  });
  it('knows channels whose keys pick sounds', () => {
    const smp = (x: object) => ({ kind: 'sample', ...x }) as unknown as Channel;
    expect(keysPickSounds(smp({}))).toBe(false);
    expect(keysPickSounds(smp({ slices: [0.5] }))).toBe(true);
    expect(keysPickSounds(smp({ chop: { params: {} } }))).toBe(true);
    expect(keysPickSounds(smp({ chop: { params: { mode: 2 } } }))).toBe(false);
    expect(keysPickSounds({ kind: 'stinRack', rack: { mode: 'drums' } } as unknown as Channel)).toBe(true);
  });
  it('the mock keeps them, and drops them at their defaults as the engine does', async () => {
    vi.stubGlobal('window', {});
    const be = new MockBackend();
    const put = async (func: ChanFunc) => {
      const ch = structuredClone((await be.getState()).project.channels![0]);
      await be.applyOps([{ op: 'putChannel', channel: { ...ch, func } }]);
      return (await be.getState()).project.channels![0].func!;
    };
    const stab = presetChord('stab'), scale = { ...scaleFxDefault(), on: true };
    expect(await put(withFx({ stinScale: scale, stinChord: stab }))).toMatchObject({ stinScale: scale, stinChord: stab });
    const back = await put(withFx({ stinScale: scaleFxDefault(), stinChord: chordFxDefault() }));
    expect('stinScale' in back || 'stinChord' in back).toBe(false);
    be.dispose();
    vi.unstubAllGlobals();
  });
});
