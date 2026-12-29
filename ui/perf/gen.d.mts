import type { Project } from '../src/api/types';
export function generate(name: 'small' | 'large'): Project;
export function describe(project: Project): {
  tracks: number; inserts: number; effects: number; clips: number;
  clipKinds: Record<string, number>; patterns: number; maxPatternNotes: number;
  automations: number; sources: number; jsonKiB: number; fingerprint: string;
};
