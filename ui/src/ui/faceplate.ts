// Which effects lay their controls out as a rack panel of their own (styles.css, "device panels"). The colors are the
// theme's on every one of them.
import type { FxKind } from '../api/types';

export type FxFace = 'blackface' | 'vocoder';

/** Effects with a panel layout of their own. */
export const FX_FACE: Partial<Record<FxKind, FxFace>> = {
  comp: 'blackface', fet: 'blackface',
  vocoder: 'vocoder',
};
