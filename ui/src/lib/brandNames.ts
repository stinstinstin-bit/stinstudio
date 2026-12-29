// StinStudio-owned display identity only. Never substitute names in the engine catalog,
// project data, file paths, presets, plugin vendors, parameter names or waveform options.
type BrandName = { label: string; legacy: string; roles: readonly string[] };
export const OWNED_INSTRUMENTS = {
  vertex: { label: 'Signalcut', legacy: 'Vertex', roles: ['synth', 'wavetable synthesizer'] },
  pulse: { label: 'Pocket', legacy: 'Pulse', roles: ['drum machine', 'drum instrument'] },
  chop: { label: 'Cutshop', legacy: 'Chop', roles: ['sampler', 'slicer'] },
  grove: { label: 'Aftergroove', legacy: 'Grove', roles: ['texture instrument', 'granular'] },
  hybrid: { label: 'Collage', legacy: 'Hybrid', roles: ['sample synth', 'hybrid synthesizer'] },
} as const satisfies Record<string, BrandName>;
export const OWNED_TOOLS = {
  nebula: { label: 'The Stash', legacy: 'Nebula', roles: ['sound search', 'sample finder', 'sample stash', 'crate digging'] },
  compass: { label: 'Earline', legacy: 'Compass', roles: ['song guide', 'production coach'] },
  dig: { label: 'Deep Cut', legacy: 'Dig', roles: ['related sounds', 'sample matching'] },
  styles: { label: 'Fingerprints', legacy: 'Styles', roles: ['style presets', 'song templates'] },
  trackpad: { label: 'Touchdeck', legacy: 'Trackpad', roles: ['performance pad', 'touch control'] },
} as const satisfies Record<string, BrandName>;
export const OWNED_EFFECTS = {
  carve: { label: 'Trimline', legacy: 'Carve', roles: ['equalizer', 'dynamic EQ'] },
  contour: { label: 'Curvework', legacy: 'Contour', roles: ['dynamics', 'sidechain'] },
  crest: { label: 'Ceiling', legacy: 'Crest', roles: ['limiter', 'loudness'] },
  expanse: { label: 'Airroom', legacy: 'Expanse', roles: ['reverb', 'space'] },
  forge: { label: 'Redline', legacy: 'Forge', roles: ['saturation', 'distortion'] },
  grip: { label: 'Lockstep', legacy: 'Grip', roles: ['compressor', 'compression'] },
  grove: { label: 'Aftergroove', legacy: 'Grove', roles: ['granular', 'texture effect'] },
  gyre: { label: 'Spinback', legacy: 'Gyre', roles: ['modulation', 'motion'] },
  lens: { label: 'Scope', legacy: 'Lens', roles: ['analyzer', 'meter'] },
  lyric: { label: 'Mouthprint', legacy: 'Lyric', roles: ['vocal processing', 'voice'] },
  patina: { label: 'Waxwear', legacy: 'Patina', roles: ['lo-fi', 'tape'] },
  bloom: { label: 'Inkwash', legacy: 'Bloom', roles: ['granular', 'ambient'] },
  build: { label: 'Lift', legacy: 'Build', roles: ['transition', 'riser'] },
  keystone: { label: 'Chordprint', legacy: 'Keystone', roles: ['chord generator', 'MIDI'] },
} as const satisfies Record<string, BrandName>;
const lookup = (list: Record<string, BrandName>, key: string): BrandName | undefined =>
  Object.hasOwn(list, key) ? list[key] : undefined;
export const instrumentDisplayName = (id: string, fallback: string) => lookup(OWNED_INSTRUMENTS, id)?.label ?? fallback;
export const toolDisplayName = (id: string, fallback: string) => lookup(OWNED_TOOLS, id)?.label ?? fallback;
export const fxDisplayName = (id: string, fallback: string) => lookup(OWNED_EFFECTS, id)?.label ?? fallback;
const aliases = (list: Record<string, BrandName>, id: string): readonly string[] => {
  const b = lookup(list, id);
  return b ? [b.legacy, b.label, ...b.roles] : [];
};
export const instrumentBrandAliases = (id: string) => aliases(OWNED_INSTRUMENTS, id);
export const toolBrandAliases = (id: string) => aliases(OWNED_TOOLS, id);
export const fxBrandAliases = (id: string) => aliases(OWNED_EFFECTS, id);

export const instrumentBrandRole = (id: string) => lookup(OWNED_INSTRUMENTS, id)?.roles[0] ?? '';
export const toolBrandRole = (id: string) => lookup(OWNED_TOOLS, id)?.roles[0] ?? '';
export const fxBrandRole = (id: string) => lookup(OWNED_EFFECTS, id)?.roles[0] ?? '';
