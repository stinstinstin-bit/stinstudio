import { describe, expect, it } from 'vitest';
import { osName, versionInfoText } from './about';

describe('osName', () => {
  it.each([
    ['Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0', 'Windows'],
    ['Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)', 'macOS'],
    ['Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko)', 'Linux'],
    ['', null],
  ])('%s → %s', (ua, want) => expect(osName(ua)).toBe(want));
});

describe('versionInfoText', () => {
  it('names the version, its release date and the system', () => {
    expect(versionInfoText({ version: '0.9.40', date: '2026-12-01', os: 'Windows' })).toBe('StinStudio 0.9.40 (released 2026-12-01)\nOS: Windows');
  });
  it('leaves out what is not known instead of guessing', () => {
    expect(versionInfoText({ version: '0.9.41-dev', date: null, os: null })).toBe('StinStudio 0.9.41-dev');
    expect(versionInfoText({ version: null, date: null, os: 'Linux' })).toBe('StinStudio (version unknown)\nOS: Linux');
  });
});
