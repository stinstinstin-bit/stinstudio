import { describe, expect, it } from 'vitest';
import { render } from '@solidjs/testing-library';
import { settle } from '../test/settle';
import { setPref } from '../state/prefs';
import { Pulse, Sky, starCount } from './Sky';

describe('the live background', () => {
  it('follows the song and comes to rest when it stops', () => {
    const p = new Pulse();
    p.step(0.9, 0.033); expect(p.kick).toBeGreaterThan(0.5);
    for (let i = 0; i < 30; i++) p.step(0.6, 0.033);
    expect(p.level).toBeGreaterThan(0.4); expect(p.level).toBeLessThanOrEqual(1);
    for (let i = 0; i < 90; i++) p.step(0, 0.033);
    expect(p.level).toBeLessThan(0.01); expect(p.kick).toBeLessThan(0.01);
  });
  it('stays small on any screen', () => {
    expect(starCount('quiet', 220, 900)).toBeLessThan(30);
    expect(starCount('visual', 7680, 4320)).toBe(320);
  });
  it('is gone when switched off, and takes no clicks or focus', () => {
    const { container } = render(() => <Sky mode="quiet" />); settle();
    expect(container.querySelector('canvas')?.getAttribute('aria-hidden')).toBe('true');
    setPref('liveSky', false); settle(); expect(container.querySelector('canvas')).toBeNull();
    setPref('liveSky', true); settle(); expect(container.querySelector('canvas')).not.toBeNull();
  });
});
