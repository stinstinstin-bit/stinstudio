import { describe, expect, it } from 'vitest';
import { chanFuncDefault, samplerDefault, type Channel, type Note } from '../api/types';
import { FACTORY_FILES, libPath } from './factory';
import { asTrackSound, isSlideBass, SLIDE_MS, slideOff, slideOn, slidePairs, slides, swapFunc } from './slideBass';

const smp = (name: string, more = {}): Channel => ({ id: 1, name, color: '#fff', kind: 'sample', source: 2, sampler: samplerDefault(), vol: 1, pan: 0, mute: false, solo: false, insert: null, root: 36, ...more }) as Channel;
const mine = { path: '/x/a.wav' };

describe('which sounds slide', () => {
  it.each(['808 Dark', 'TR808_C#', 'Spinz 808s', 'Zay808', 'Phat 808', 'Sub_Bass_01', 'SubBass C', 'Deep Sub', 'Sliding Bass', 'Bass Glide'])('%s does', n => expect(isSlideBass(smp(n), mine)).toBe(true));
  it.each(['808 Kick', 'Kick808', '808 Snare', '808_OpenHat', '808 Cowbell', 'Grand Piano', 'Warm Pad', 'Sub Drop', 'Subway', '1808', 'Rock Bass', 'Submarine Keys'])('%s does not', n => expect(isSlideBass(smp(n), mine)).toBe(false));
  it('the standard library: every tuned 808, nothing else', () => {
    const yes = FACTORY_FILES.filter(f => isSlideBass(smp(f.name), { path: libPath(f.file) }));
    expect(yes.map(f => f.file)).toEqual(FACTORY_FILES.filter(f => f.file.startsWith('bass-808')).map(f => f.file));
  });
  it('an 808 cut into slices, and other instruments, stay', () => {
    expect(isSlideBass(smp('808 Dark', { slices: [0, 0.5] }), mine)).toBe(false);
    expect(isSlideBass({ ...smp('808 Dark'), kind: 'keys' } as Channel)).toBe(false);
  });
});

describe('a new track sound', () => {
  it('an 808 starts sliding; a drum, and a channel already set up, are left as they are', () => {
    expect(asTrackSound(smp('808 Dark'), mine).func).toMatchObject({ mono: true, glide: SLIDE_MS });
    const kick = smp('Kick'), set = smp('808 Dark', { func: chanFuncDefault() });
    expect(asTrackSound(kick, mine)).toBe(kick);
    expect(asTrackSound(set, mine)).toBe(set);
  });
  it('another sample on the track: slides with an 808, stops with a piano, keeps what the person set', () => {
    const on = slideOn(), a = smp('808 Dark', { func: on });
    expect(swapFunc(smp('Kick'), mine, smp('808 Dark'), mine)).toMatchObject({ mono: true, glide: SLIDE_MS });
    expect(swapFunc(a, mine, smp('Piano'), mine)).toMatchObject({ mono: false, glide: 0 });
    expect(swapFunc(a, mine, smp('808 Deep'), mine)).toBeUndefined();
    expect(swapFunc(smp('808 Dark', { func: slideOff(on, true) }), mine, smp('808 Deep'), mine)).toBeUndefined();
    expect(swapFunc(smp('808 Dark', { func: { ...on, glide: 300 } }), mine, smp('Piano'), mine)).toBeUndefined();
  });
  it('off and on again keeps the other functions', () => {
    const f = { ...slideOn(), swing: 0.4 };
    expect(slideOff(f, true)).toMatchObject({ mono: true, glide: 0, swing: 0.4 });
    expect(slides(smp('808', { func: slideOff(f, true) }))).toBe(false);
    expect(slideOn(slideOff(f, false))).toMatchObject({ mono: true, glide: SLIDE_MS, swing: 0.4 });
  });
});

describe('which notes slide', () => {
  const c = smp('808', { func: slideOn() });
  const n = (step: number, len: number, p: number, more = {}): Note => ({ ch: 1, step, len, p, ...more });
  it('overlapping ones; not notes that only touch, are muted, or belong to another sound', () => {
    expect(slidePairs([n(0, 5, 36), n(4, 4, 40), n(8, 2, 43)], c)).toEqual([[0, 1]]);
    expect(slidePairs([n(0, 5, 36), n(4, 4, 40, { muted: true })], c)).toEqual([]);
    expect(slidePairs([n(0, 5, 36), n(4, 4, 40, { ch: 9 })], c)).toEqual([]);
  });
  it('a long note carries several, one after the other', () => {
    expect(slidePairs([n(0, 16, 36), n(4, 2, 40), n(8, 2, 43)], c)).toEqual([[0, 1], [1, 2]]);
  });
  it('none with the slide off', () => {
    expect(slidePairs([n(0, 5, 36), n(4, 4, 40)], smp('808', { func: slideOff(slideOn(), true) }))).toEqual([]);
  });
});
