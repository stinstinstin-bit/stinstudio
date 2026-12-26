// Help ▸ About StinStudio: what the dialog shows and the text "Copy version info" puts on the clipboard.

/** The licence StinStudio ships under (Cargo.toml `license`, the repository's LICENSE file). */
export const LICENSE_NAME = 'GNU AGPL-3.0';

/** The operating system from the webview's user agent (WebView2, WebKit on macOS, WebKitGTK); null when unknown. */
export function osName(ua: string): string | null {
  if (/Windows/i.test(ua)) return 'Windows';
  if (/Mac OS X|Macintosh/i.test(ua)) return 'macOS';
  if (/Linux|X11/i.test(ua)) return 'Linux';
  return null;
}

export interface AboutInfo {
  /** The running version (`app_info`); null when it could not be read. */
  version: string | null;
  /** The release date of exactly this version from the bundled CHANGELOG (`YYYY-MM-DD`), null for a build it does not list. */
  date: string | null;
  os: string | null;
}

/** Plain English lines for a bug report or a support question, whatever the UI language. */
export function versionInfoText(i: AboutInfo): string {
  const lines = [i.version ? `StinStudio ${i.version}${i.date ? ` (released ${i.date})` : ''}` : 'StinStudio (version unknown)'];
  if (i.os) lines.push(`OS: ${i.os}`);
  return lines.join('\n');
}
