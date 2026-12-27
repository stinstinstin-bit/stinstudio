/** The app's mark: two halves of a wave, one turned against the other (app/icons/stinstudio-logo.svg). */
export function Logo(p: { size: number }) {
  return (
    <svg class="logo" width={p.size} height={p.size} viewBox="0 0 64 64" aria-hidden="true">
      <rect width="64" height="64" rx="14" fill="var(--logo-tile)" />
      <path d="M32 8a12 12 0 0 0 0 24z" fill="var(--logo-top)" /><path d="M32 32a12 12 0 0 1 0 24z" fill="var(--logo-low)" />
    </svg>
  );
}
