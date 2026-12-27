# Windows code signing (SignPath)

The Windows app and installer are Authenticode-signed for free by
[SignPath Foundation](https://signpath.org), so Windows shows "SignPath Foundation" as the
publisher instead of "Unknown publisher", and SmartScreen and Defender treat the download
better. The public policy is [CODE_SIGNING_POLICY.md](../CODE_SIGNING_POLICY.md); the terms are
at <https://signpath.org/terms>.

Release signing is off until the repository variable `SIGNPATH_RELEASE_SIGNING` is `true`.
Until then the release workflow builds Windows with `tauri-action` exactly as before, unsigned.
The signing steps live in `.github/actions/windows-signed-build`, shared by the release and the
test workflow; the SignPath organization ID (`af153599-…`) is written there, it is not secret.

## How a signed release is built

`.github/workflows/release.yml`, Windows job, when `SIGNPATH_RELEASE_SIGNING` is `true`:

1. `tauri build --no-bundle` builds `target/release/wave-app.exe`.
2. The exe is uploaded as the workflow artifact `unsigned-app` and sent to SignPath
   (artifact configuration `app`). The job waits, for up to 2 hours, until an approver
   approves the request in SignPath; then it downloads the signed exe.
3. `tauri bundle --no-binary-patching --bundles nsis` builds the installer around the signed exe
   (without binary patching, which would rewrite the signed exe and break its signature).
4. The installer goes through SignPath the same way (artifact configuration `installer`).
5. The job checks both Authenticode signatures, then signs the installer with the updater's
   minisign key (`tauri signer sign`). This must come last: Authenticode changes the bytes,
   and the updater refuses a file whose `.sig` does not match.
6. `node scripts/release-admin.mjs publish-windows` creates the release (Windows builds first),
   uploads the installer and its `.sig`, and writes the Windows entries of `latest.json`. The
   Linux and macOS jobs then add themselves with `tauri-action` as before.

So each release asks for **two approvals** in SignPath: the app, then the installer, a few
minutes apart. SignPath emails the approvers when a request waits.

## Setup

SignPath Foundation creates the organization "StinStudio [OSS]" with the project `stinstudio`, the
GitHub.com trusted build system, a CI user ("CI builds") and two signing policies:
`test-signing` (SignPath's test certificate, usable at once) and `release-signing` (the
Foundation's certificate, ordered only after a test signing has worked). Then:

1. Confirm the CI user's notification e-mail (the link SignPath sends).
2. In the project, add two artifact configurations, pasting the files from
   `.signpath/artifact-configurations/`: slug `app` (`app.xml`) and slug `installer`
   (`installer.xml`). Both require the release's version, which the workflow passes, and check
   that the file says "StinStudio" and that version.
3. Install the SignPath GitHub App on the repository, if SignPath asks for it.
4. Create an API token for the CI user (Users → CI builds → API token) and save it as the
   repository secret `SIGNPATH_API_TOKEN` (GitHub: Settings → Secrets and variables → Actions).
5. Run **Actions → Windows signing test → Run workflow** and approve both requests in SignPath.
   The run keeps the test-signed installer and app as its artifact `signed-windows-test`;
   Windows does not trust the test certificate, so they still warn when started. Tell SignPath
   Foundation that the test signing worked; they then issue the release certificate.
6. When `release-signing` is valid, set the repository **variable** `SIGNPATH_RELEASE_SIGNING`
   to `true` (same page → Variables). The next release is signed.

If a slug differs, change it in `.github/actions/windows-signed-build/action.yml`.

## When something fails

* **The job timed out waiting:** nobody approved within 2 hours (each wait is capped so both fit in GitHub's 6-hour job limit). Re-run the job and approve.
* **SignPath rejected the request:** its page (linked from the job log) says which rule failed,
  for example a product name or version that does not match the artifact configuration.
* **To publish unsigned in an emergency:** set `SIGNPATH_RELEASE_SIGNING` to `false` and
  re-run the workflow; Windows is built with `tauri-action` again.
