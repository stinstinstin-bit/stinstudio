# Releasing StinStudio

A release is one commit; the workflow does the rest. Installed copies find it by themselves
(downloading it in the background, then offering "Restart to update" under the menus) and
show its notes after the restart.

## Each release

1. Bump `version` in `app/tauri.conf.json` (the version the app, the installers and the updater use).
2. Add a section to the top of `CHANGELOG.md` (or rename `## Unreleased`, where changes made
   since the last release collect, and drop its reminder line): `## 0.9.4 — 2026-12-01`, then `### Added`,
   `### Changed`, `### Fixed` with bullets written for musicians. The release workflow stops
   when the section is missing or empty, so a release cannot go out without notes.
3. Push to `main` with `[release]` in the commit message (or push a `v*` tag, or run the
   workflow by hand). Releases from `main` wait for the CI push run on that exact commit to succeed; a failed or cancelled run blocks publication. `tauri-action` builds Windows (with ASIO), Linux and macOS one after the
   other, signs the installers, creates the GitHub release and uploads `latest.json`. The notes
   end with a **Thanks** section (`scripts/release-thanks.mjs`): everyone who committed since the
   previous release and everyone who reported an issue it closed, except maintainers and bots
   (`MAINTAINERS` in the script). If that lookup fails, the section is left out and the release still goes out. Once
   SignPath signing is set up, Windows is built and Authenticode-signed by the workflow's own
   steps instead and waits for two approvals in SignPath ([code-signing.md](code-signing.md)).

## What a release contains

* Windows: `WAVE_<v>_x64-setup.exe` (NSIS). No `.msi`: it was the same app a second time, and
  the updater installs the NSIS one anyway (`updaterJsonPreferNsis`).
* Linux: `.AppImage` (any distribution; the most downloaded), `.deb` and `.rpm`.
* macOS (Apple Silicon, 13.4 or newer): `StinStudio_<v>_aarch64.dmg`, plus the `.app.tar.gz` the
  updater installs. 13.4 is what ONNX Runtime's prebuilt library (stems, pitch) needs; `app/build.rs`
  links clang's runtime for it. The app is ad-hoc signed, not notarized (that needs an Apple
  Developer account): the first start asks for System Settings → Privacy & Security → Open Anyway.
  The app bundles the native Demo Synth VST3. `.github/workflows/macos.yml` builds it on demand.
* A `.sig` beside each (the updater's signature) and `latest.json`.
* `updater-<installer>`: a byte-for-byte copy of the Windows `-setup.exe` and the Linux
  `.AppImage`, `.deb` and `.rpm`, uploaded by the `updater-assets` job after every platform is
  built (`node scripts/release-admin.mjs updater-copies <tag>`). It checks each copy's size and
  SHA-256 against the original, then rewrites `latest.json` to point at the copies, so the
  installers' download counters count people and the copies count in-app updates. The macOS
  `.app.tar.gz` is updater-only already. The signatures stay valid: the updater checks the
  bytes and the signed version, not the file name, and detects the package type from its
  content, so every installed version updates the same way. The release notes tell people
  which files to download; the website's buttons skip `updater-` files.

The bundle list is `bundles` in the matrix of `.github/workflows/release.yml`. Every installer
carries the StinStudio Instruments piano, which `scripts/fetch-keys.mjs` cuts to what the app plays before
the build (138 MB of downloads become about 23 MB; see `docs/keys.md`). The AppImage is the
largest because it also carries its own WebKit and GTK.

## What the updater uses

* `latest.json` on the latest release, found at
  `https://github.com/stinstinstin-bit/stinstudio/releases/latest/download/latest.json`. Pre-releases
  are not "latest", so they never reach users.
* The `notes` in `latest.json` are the release body above the first `---` line: the CHANGELOG
  section. The part under the rule (install tips) stays on the release page.
* Every installer is signed with a minisign key (the Windows one after its Authenticode
  signature, see [code-signing.md](code-signing.md)). The app refuses a download whose signature
  does not match `plugins.updater.pubkey` in `app/tauri.conf.json`.
* After an update, the first start shows the notes of every version since the last one
  shown (`seenVersion` in `settings.json`), read from the `CHANGELOG.md` bundled into the UI.

## Statistics and retention

`.github/workflows/release-stats.yml` runs once a day (03:17 UTC), by hand, or after changes to the statistics code:

1. It writes stars, forks and every release's download counters to the `stats` branch
   (`node scripts/release-admin.mjs stats <dir>`; the branch's README explains the files and
   the channels: manual, update, shared for releases before the copies, manifest, signature,
   resource). Nothing is collected from the app.
2. It pushes that snapshot, and only then applies the retention policy in
   `.github/release-retention.json`: keep the newest `keep_latest` app releases (`v1.2.3`
   tags), the `milestones`, any tag matching a `protect` regular expression, the latest release
   and every release the current `latest.json` downloads from. Drafts, pre-releases and other
   tags (the `models-…` releases the app downloads models from) are never touched. Only the
   GitHub release is deleted; its git tag stays. Each deletion is refused unless the release is
   in that day's snapshot, and is logged with its final counts in `deletions.csv`, so its
   numbers survive in `history.json`.

Scheduled runs apply retention. A run by hand only prints the plan unless `retention` is set
to `apply`; pushes that change the statistics code take a snapshot only.

The README badge uses the lifetime total in `stats/history.json`, not the live list of releases.
It includes every tracked release file (including updater packages, manifests, signatures and
models), so it is not an install count. Downloads lost before the first snapshot cannot be
recovered. For installer counts, see the separate `manual` and `shared` channels.
`"enabled": false` in the policy turns deletion off. Add a tag to `milestones` to keep a
release for good.

A manual download is not a unique installation, and an update download is not a finished
update: an install can retry, and one person can download on two computers.

## The signing key

* The **private** key lives in the repository secret `TAURI_SIGNING_PRIVATE_KEY` (Settings →
  Secrets and variables → Actions). It has no password; if you add one, also set
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Keep a backup outside GitHub: **without it no update
  can be published to existing installs**, and replacing the key means every user installs by hand once.
* Local builds do not need it: `createUpdaterArtifacts` is switched on only by
  `app/tauri.release.conf.json`, which the release workflow passes with `--config`.
* A new pair: `pnpm --dir ui dlx @tauri-apps/cli signer generate -w <file>`; put the contents of
  `<file>.pub` into `plugins.updater.pubkey`.

## First release with the updater

Copies older than 0.9.3 have no updater: install 0.9.3 by hand once. To test the whole round
trip, publish two consecutive versions and update the first from the second.
