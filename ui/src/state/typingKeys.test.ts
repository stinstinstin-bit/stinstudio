import { describe, expect, it, vi } from 'vitest';

// The typing keyboard comes back the way the user left it (FL Studio keeps it on across restarts).
const notes: { ch: number; key: number; vel?: number; on: boolean; capture?: boolean }[] = [];
const pluginTyping: boolean[] = [], pedal: boolean[] = [];
vi.mock('../api/backend', () => ({ be: () => ({
  typingNote: async (n: { ch: number; key: number; vel?: number; on: boolean; capture?: boolean }) => void notes.push(n),
  typingSustain: async (down: boolean) => void pedal.push(down),
  pluginTypingKeys: async (on: boolean) => void pluginTyping.push(on),
}) }));
vi.mock('./ui', () => ({ say: () => {} }));
// the song key the scale layout follows (state/songKey reads the store: here it is whatever a test sets)
let songKeyNow: { root: number; scale: number; from: 'set' | 'tune' | 'none' } = { root: 0, scale: 1, from: 'none' };
vi.mock('./songKey', () => ({ songKey: () => songKeyNow, keyName: (k: { root: number; scale: number }) => `${k.root}/${k.scale}` }));

const store = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, v),
  removeItem: (k: string) => void store.delete(k),
});

async function boot(saved?: object) {
  store.clear();
  if (saved) store.set('wave.typingKeys', JSON.stringify(saved));
  vi.resetModules();
  return import('./typingKeys');
}

describe('typing keyboard across launches', () => {
  it('starts off on a first launch', async () => {
    expect((await boot()).typingOn()).toBe(false);
  });

  it('comes back on when it was left on, with its octave', async () => {
    const m = await boot({ on: true, base: 48 });
    expect(m.typingOn()).toBe(true);
    expect(m.typingBase()).toBe(48);
  });

  it('remembers switching it off', async () => {
    const m = await boot({ on: true, base: 60 });
    m.setTypingOn(false);
    expect(JSON.parse(store.get('wave.typingKeys')!)).toMatchObject({ on: false });
    expect((await import('./typingKeys')).typingOn()).toBe(false);
  });
});

describe('keys from a focused plugin window', () => {
  it('plugin windows hear when the typing keyboard turns on or off', async () => {
    const m = await boot();
    pluginTyping.length = 0;
    m.setTypingOn(true);
    m.setTypingOn(false);
    expect(pluginTyping).toEqual([true, false]);
    m.syncTypingToPlugins();
    expect(pluginTyping.at(-1)).toBe(false);
  });

  it('a piano key from a plugin window plays and ends a note on the target channel, as in the main window', async () => {
    const m = await boot({ on: true, base: 60, layout: 'rows' });
    notes.length = 0;
    const k = { code: 'KeyX', key: 'x', shift: true, ctrl: false, alt: false };
    expect(m.typingDown(m.pluginKeyEvent({ ...k, down: true }), () => 7)).toBe(true);
    expect(m.typingHeld()).toEqual([62]);
    m.typingUp(m.pluginKeyEvent({ ...k, down: false }));
    expect(notes).toEqual([{ ch: 7, key: 62, vel: 1, on: true, capture: true }, { ch: 7, key: 62, on: false, capture: true }]);
    expect(m.typingHeld()).toEqual([]);
  });

  it('Ctrl+letters from a plugin window are not notes', async () => {
    const m = await boot({ on: true, base: 60 });
    const e = m.pluginKeyEvent({ code: 'KeyT', key: 't', down: true, shift: false, ctrl: true, alt: false });
    expect(m.isTypingKey(e)).toBe(false);
    expect(e.target).toBeNull();
  });
});

describe('song scale layout', () => {
  const press = (m: Awaited<ReturnType<typeof boot>>, code: string) => {
    const e = { code, key: '', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, repeat: false, preventDefault() {}, stopPropagation() {} } as unknown as KeyboardEvent;
    m.typingDown(e, () => 1);
    const k = m.typingHeld().at(-1);
    m.typingUp(e);
    return k;
  };

  it('every key plays a note of the song scale: rows climb the scale from its root, an octave apart', async () => {
    songKeyNow = { root: 9, scale: 2, from: 'set' }; // A minor
    const m = await boot({ on: true, base: 60, layout: 'scale' });
    expect(m.typingLayout()).toBe('scale');
    // Z X C V B N M: A4 B4 C5 D5 E5 F5 G5, then , = A5
    expect(['KeyZ', 'KeyX', 'KeyC', 'KeyV', 'KeyB', 'KeyN', 'KeyM', 'Comma'].map(c => press(m, c))).toEqual([69, 71, 72, 74, 76, 77, 79, 81]);
    // the A row starts an octave up, the Q row two
    expect(press(m, 'KeyA')).toBe(81);
    expect(press(m, 'KeyQ')).toBe(93);
    // nothing outside A minor, whatever key is pressed
    const aMinor = new Set([9, 11, 0, 2, 4, 5, 7]);
    for (const c of ['KeyZ', 'KeyX', 'KeyC', 'KeyV', 'KeyB', 'KeyN', 'KeyM', 'Comma', 'Period', 'Slash', 'KeyA', 'KeyS', 'KeyD', 'KeyF', 'KeyG', 'KeyH', 'KeyJ', 'KeyK', 'KeyL', 'Semicolon', 'Quote', 'KeyQ', 'KeyW', 'KeyE', 'KeyR', 'KeyT', 'KeyY', 'KeyU', 'KeyI', 'KeyO', 'KeyP', 'BracketLeft', 'BracketRight']) {
      expect(aMinor.has(press(m, c)! % 12), c).toBe(true);
    }
    // the piano layout's other digits are not notes here (1 to 7 are the chord keys)
    expect(m.isTypingKey({ code: 'Digit9', ctrlKey: false, metaKey: false, altKey: false } as KeyboardEvent)).toBe(false);
  });

  it('keys 1 to 7 play the chords of the song key, a triad of its thirds, under the letter rows', async () => {
    songKeyNow = { root: 9, scale: 2, from: 'set' }; // A minor
    const m = await boot({ on: true, base: 60, layout: 'scale' });
    // 1 = Am (A3 C4 E4), 3 = C (C4 E4 G4), 5 = Em (E4 G4 B4), 7 = G (G4 B4 D5)
    expect(m.chordFor('Digit1')).toEqual([57, 60, 64]);
    expect(m.chordFor('Digit3')).toEqual([60, 64, 67]);
    expect(m.chordFor('Digit5')).toEqual([64, 67, 71]);
    expect(m.chordFor('Digit7')).toEqual([67, 71, 74]);
    notes.length = 0;
    const e = { code: 'Digit4', key: '', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, repeat: false, preventDefault() {}, stopPropagation() {} } as unknown as KeyboardEvent;
    expect(m.typingDown(e, () => 3)).toBe(true);
    expect(m.typingHeld()).toEqual([62, 65, 69]); // Dm
    m.typingUp(e);
    expect(notes.filter(n => n.on).map(n => n.key)).toEqual([62, 65, 69]);
    expect(notes.filter(n => !n.on).map(n => n.key)).toEqual([62, 65, 69]);
    expect(m.typingHeld()).toEqual([]);
  });

  it('the two-row layout has no chord keys (its digits are black keys)', async () => {
    songKeyNow = { root: 0, scale: 1, from: 'set' };
    const m = await boot({ on: true, base: 60, layout: 'rows' });
    expect(m.chordFor('Digit2')).toBeNull();
    expect(press(m, 'Digit2')).toBe(73);
  });

  it('follows the song key as it changes, pentatonics and modes included', async () => {
    songKeyNow = { root: 0, scale: 4, from: 'set' }; // C minor pentatonic: C Eb F G Bb
    const m = await boot({ on: true, base: 60, layout: 'scale' });
    expect(['KeyZ', 'KeyX', 'KeyC', 'KeyV', 'KeyB', 'KeyN'].map(c => press(m, c))).toEqual([60, 63, 65, 67, 70, 72]);
    songKeyNow = { root: 2, scale: 7, from: 'set' }; // D dorian
    expect(press(m, 'KeyB')).toBe(62 + 7); // the 5th degree: A
    expect(press(m, 'KeyN')).toBe(62 + 9); // the dorian sixth: B
  });

  it('with no song key it plays C major; the piano layout is untouched and the choice is remembered', async () => {
    songKeyNow = { root: 0, scale: 1, from: 'none' };
    const m = await boot({ on: true, base: 60, layout: 'piano' }); // an older version's name
    expect(m.typingLayout()).toBe('straight');
    expect(press(m, 'KeyS')).toBe(62); // straight: S = D
    m.setTypingLayout('scale');
    expect(press(m, 'KeyX')).toBe(62); // scale (C major): X = D
    expect(press(m, 'KeyS')).toBe(74); // A row, 2nd degree an octave up
    expect(JSON.parse(store.get('wave.typingKeys')!)).toMatchObject({ layout: 'scale' });
    expect(pluginTyping.length).toBeGreaterThan(0);
  });
});

describe('review: the top octaves and plugin windows', () => {
  it('high octaves stay in the scale (an octave down past MIDI 127, never clamped to B)', async () => {
    songKeyNow = { root: 5, scale: 1, from: 'set' }; // F major
    const m = await boot({ on: true, base: 96, layout: 'scale' });
    const fMajor = new Set([5, 7, 9, 10, 0, 2, 4]);
    for (const c of ['KeyQ', 'KeyW', 'KeyE', 'KeyR', 'KeyT', 'BracketRight', 'KeyA', 'Quote']) {
      const k = m.keyFor(c)!;
      expect(k).toBeLessThanOrEqual(127);
      expect(fMajor.has(k % 12), `${c} → ${k}`).toBe(true);
    }
  });
});

describe('straight layout', () => {
  const ev = (code: string, o: Partial<KeyboardEvent> = {}) => ({ code, key: '', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, repeat: false, preventDefault() {}, stopPropagation() {}, ...o }) as unknown as KeyboardEvent;

  it('is the default: the middle row is the white keys, the row above the black ones', async () => {
    const m = await boot({ on: true, base: 60 });
    expect(['KeyA', 'KeyS', 'KeyD', 'KeyF', 'KeyG', 'KeyH', 'KeyJ', 'KeyK', 'KeyL', 'Semicolon', 'Quote'].map(m.keyFor)).toEqual([60, 62, 64, 65, 67, 69, 71, 72, 74, 76, 77]);
    expect(['KeyW', 'KeyE', 'KeyT', 'KeyY', 'KeyU', 'KeyO', 'KeyP'].map(m.keyFor)).toEqual([61, 63, 66, 68, 70, 73, 75]);
  });
  it('Z and X move the octave; the other letters, and all of them with Shift, keep their shortcuts', async () => {
    const m = await boot({ on: true, base: 60 });
    expect(m.typingDown(ev('KeyX'), () => 1)).toBe(true);
    expect(m.typingBase()).toBe(72);
    m.typingDown(ev('KeyZ'), () => 1); m.typingDown(ev('KeyZ'), () => 1);
    expect(m.typingBase()).toBe(48);
    for (const c of ['KeyR', 'KeyC', 'Space', 'Digit2']) expect(m.isTypingKey(ev(c)), c).toBe(false);
    expect(m.isTypingKey(ev('KeyS', { shiftKey: true }))).toBe(false);
    expect(m.isTypingKey(ev('KeyS', { ctrlKey: true }))).toBe(false);
  });
  it('Tab is the pedal: held it rings, two taps keep it down, the next tap lets go, leaving the window too', async () => {
    const m = await boot({ on: true, base: 60 });
    const tap = () => { m.typingDown(ev('Tab'), () => 1); m.typingUp(ev('Tab')); };
    pedal.length = 0;
    m.typingDown(ev('Tab'), () => 1); m.typingDown(ev('Tab', { repeat: true }), () => 1);
    expect([m.typingPedal(), ...pedal]).toEqual(['down', true]);
    m.typingUp(ev('Tab'));
    expect([m.typingPedal(), ...pedal]).toEqual(['up', true, false]);
    pedal.length = 0; tap(); // the second tap within a moment of the first
    expect([m.typingPedal(), ...pedal]).toEqual(['kept', true]);
    tap();
    expect([m.typingPedal(), ...pedal]).toEqual(['up', true, false]);
    pedal.length = 0; tap(); m.togglePedal(); m.releaseAll();
    expect(pedal.at(-1)).toBe(false);
    m.setTypingOn(false);
    expect(m.isTypingKey(ev('Tab'))).toBe(false);
  });
});
