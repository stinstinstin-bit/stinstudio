import { describe, expect, it } from 'vitest';
import { fxDisplayName, instrumentDisplayName, toolDisplayName, fxBrandAliases, instrumentBrandAliases, toolBrandAliases, OWNED_EFFECTS, OWNED_INSTRUMENTS, OWNED_TOOLS } from './brandNames';
import { shelfMatches } from './pluginShelf';
import { matchScore, prepare } from './fxSearch';
import { setLang, t } from './i18n';

describe('StinStudio native identity (display-only)', () => {
  it('keeps stable native IDs and original aliases; generic names and third party IDs pass through', () => {
    expect(instrumentDisplayName('vertex', 'Vertex')).toBe('Signalcut');
    expect(fxDisplayName('crest', 'Crest')).toBe('Ceiling');
    expect(toolDisplayName('nebula', 'Nebula')).toBe('Cratekeeper');
    expect(instrumentDisplayName('synth', 'Synth')).toBe('Synth');
    expect(instrumentDisplayName('vst3:Vertex', 'Vertex')).toBe('Vertex');
    expect(fxDisplayName('eq', 'Parametric EQ')).toBe('Parametric EQ');
    expect(fxDisplayName('plugin', 'Pulse')).toBe('Pulse');
    expect(toolDisplayName('other', 'Nebula')).toBe('Nebula');
  });
  it('every former instrument, tool and effect name remains searchable; role synonyms are present', () => {
    for (const [id, b] of Object.entries(OWNED_INSTRUMENTS)) {
      expect(instrumentBrandAliases(id)).toContain(b.legacy);
      expect(instrumentBrandAliases(id).some(a => shelfMatches(b.legacy, a))).toBe(true);
      expect(instrumentBrandAliases(id)).toContain(b.roles[0]);
    }
    for (const [id, b] of Object.entries(OWNED_TOOLS)) {
      expect(toolBrandAliases(id)).toContain(b.legacy);
      expect(toolBrandAliases(id).some(a => shelfMatches(b.legacy, a))).toBe(true);
      expect(toolBrandAliases(id)).toContain(b.roles[0]);
    }
    for (const [id, b] of Object.entries(OWNED_EFFECTS)) {
      expect(fxBrandAliases(id)).toContain(b.legacy);
      expect(fxBrandAliases(id)).toContain(b.roles[0]);
      expect(matchScore(b.legacy, prepare({ name: b.label, aliases: fxBrandAliases(id) }))).toBeGreaterThanOrEqual(0);
    }
  });
  it('brands the app dialogs and leaves generic labels readable', () => {
    setLang('en');
    expect(t('d.neb.title')).toBe('Cratekeeper · Sound Search');
    expect(t('d.neb.src.vertex')).toBe('Signalcut');
    expect(t('d.dig.title')).toBe('Deep Cut');
    expect(t('c.compass.title')).toBe('Earline');
    expect(t('c.tp.title')).toBe('Touchdeck');
    expect(t('st.title')).toBe('Fingerprints');
    expect(t('c.fx.sec.pulse')).toBe('Pulse');
  });
});
