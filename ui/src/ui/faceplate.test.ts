import { describe, expect, it } from 'vitest';
import { FX_FACE } from './faceplate';

describe('panel layouts', () => {
  it('the two studio compressors share one, and an effect without its own keeps the plain window', () => {
    expect(FX_FACE.fet).toBe(FX_FACE.comp);
    expect(FX_FACE.reverb).toBeUndefined();
  });
});
