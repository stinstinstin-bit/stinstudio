import { describe, expect, it } from 'vitest';
import { brightHz, padVelocity } from '../lib/trackpad';

describe('the trackpad instrument', () => {
  it('pressing harder plays louder (Force Touch), a plain trackpad press plays a medium note', () => {
    expect(padVelocity(1, 0.5)).toBeCloseTo(0.45);
    expect(padVelocity(2, 0.5)).toBeGreaterThan(padVelocity(1, 0.5));
    expect(padVelocity(3, 0.5)).toBe(1);
    expect(padVelocity(null, 0.5)).toBe(0.75);
    expect(padVelocity(null, 0.9)).toBeGreaterThan(padVelocity(null, 0.2));
  });

  it('up is brighter: the low-pass opens from 300 Hz to 20 kHz', () => {
    expect(brightHz(0)).toBe(300);
    expect(brightHz(1)).toBe(20000);
    expect(brightHz(0.5)).toBeGreaterThan(2000);
    expect(brightHz(0.5)).toBeLessThan(3000);
  });
});
