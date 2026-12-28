import { describe, expect, it } from 'vitest';
import { CHANNEL_PALETTE, gradientColors, isInRolePalette, nextChannelColor, nextRoleColor, ROLE_PALETTES, SWATCHES } from './color';

describe('nextChannelColor', () => {
  it('starts at the first palette colour', () => {
    expect(nextChannelColor([])).toBe(CHANNEL_PALETTE[0]);
  });
  it('walks the palette as channels are added, so neighbours differ', () => {
    const used: string[] = [];
    for (let i = 0; i < CHANNEL_PALETTE.length; i++) used.push(nextChannelColor(used));
    expect(used).toEqual(CHANNEL_PALETTE);
  });
  it('prefers the least used colour once the palette wraps', () => {
    const used = [...CHANNEL_PALETTE, CHANNEL_PALETTE[0], CHANNEL_PALETTE[1]];
    expect(nextChannelColor(used)).toBe(CHANNEL_PALETTE[2]);
  });
  it('never repeats the last channel’s colour, even when that one is least used', () => {
    // every colour used twice except the last channel's, which is used once
    const used = [...CHANNEL_PALETTE.slice(1), ...CHANNEL_PALETTE.slice(1), CHANNEL_PALETTE[0]];
    expect(nextChannelColor(used)).not.toBe(CHANNEL_PALETTE[0]);
  });
  it('treats colours case-insensitively (old projects may store upper-case hex)', () => {
    expect(nextChannelColor([CHANNEL_PALETTE[0].toUpperCase()])).toBe(CHANNEL_PALETTE[1]);
  });
  it('keeps every palette colour pickable from the colour menu', () => {
    for (const c of CHANNEL_PALETTE) expect(SWATCHES).toContain(c);
    expect(new Set(SWATCHES).size).toBe(SWATCHES.length);
  });
});

describe('nextRoleColor', () => {
  it('cycles shades within a semantic role family', () => {
    const used: string[] = [];
    for (let i = 0; i < ROLE_PALETTES.vocal.length; i++) used.push(nextRoleColor('vocal', used));
    expect(used).toEqual(ROLE_PALETTES.vocal);
  });
  it('falls back to CHANNEL_PALETTE when role is null or unknown', () => {
    expect(nextRoleColor(null, [])).toBe(CHANNEL_PALETTE[0]);
    expect(nextRoleColor('unknown-role', [CHANNEL_PALETTE[0]])).toBe(CHANNEL_PALETTE[1]);
  });
  it('recognises membership in a role palette case-insensitively', () => {
    expect(isInRolePalette('drums', '#E0A3DA')).toBe(true);
    expect(isInRolePalette('drums', '#4f8ef7')).toBe(false);
    expect(isInRolePalette(null, '#e0a3da')).toBe(false);
  });
});

describe('gradientColors', () => {
  it('handles empty and single-element counts', () => {
    expect(gradientColors('#4f8ef7', '#e05a8a', 0)).toEqual([]);
    expect(gradientColors('#4f8ef7', '#e05a8a', 1)).toEqual(['#4f8ef7']);
  });
  it('matches both endpoints and produces distinct smooth steps in between', () => {
    const cols = gradientColors('#4f8ef7', '#e05a8a', 5);
    expect(cols).toHaveLength(5);
    expect(cols[0]).toBe('#4f8ef7');
    expect(cols[4]).toBe('#e05a8a');
    expect(new Set(cols).size).toBe(5);
    for (const c of cols) expect(c).toMatch(/^#[0-9a-f]{6}$/);
  });
  it('interpolates from grey to blue without swinging through red', () => {
    const cols = gradientColors('#808080', '#4f8ef7', 3);
    expect(cols[0]).toBe('#808080');
    expect(cols[2]).toBe('#4f8ef7');
    // midpoint should have blue > red
    const mid = cols[1];
    const r = parseInt(mid.slice(1, 3), 16), b = parseInt(mid.slice(5, 7), 16);
    expect(b).toBeGreaterThan(r);
  });
});
