import { describe, it, expect } from 'vitest';
import { editionCursorStyle, editionCursors } from './editionCursor';

describe('native edition cursor assets', () => {
  it('has two distinct embedded 32px PNG cursor states for every edition', () => {
    const ids = ['light','dark','burnt','candy','press','afterdark','lime','cobalt','cherry','gold'] as const;
    const urls = new Set<string>();
    for (const id of ids) {
      const { normal, pointer } = editionCursors({id});
      for (const [value, mode] of [[normal,'default'],[pointer,'pointer']]) {
        const match=value.match(/^url\("(data:image\/png;base64,[^"]+)"\) 4 4, (default|pointer)$/);
        expect(match?.[2]).toBe(mode);
        const bytes=Buffer.from(match![1].split(',')[1], 'base64');
        expect(bytes.subarray(0,8).toString('hex')).toBe('89504e470d0a1a0a');
        expect(bytes.readUInt32BE(16)).toBe(32);
        expect(bytes.readUInt32BE(20)).toBe(32);
        urls.add(match![1]);
      }
    }
    expect(urls.size).toBe(20);
  });
  it('preserves every functional precision cursor mode', () => {
    for (const mode of ['text','grab','grabbing','ew-resize','ns-resize','col-resize','row-resize','crosshair','copy','not-allowed','zoom-in','move','cell','none','']) expect(editionCursorStyle(mode)).toBe(mode);
    expect(editionCursorStyle('default')).toBe('var(--edition-cursor, default)');
    expect(editionCursorStyle('pointer')).toBe('var(--edition-pointer, pointer)');
  });
});
