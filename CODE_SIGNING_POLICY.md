# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

## What is signed

The Windows release of StinStudio: the application (`StinStudio.exe`) and its installer
(`StinStudio_<version>_x64-setup.exe`), published on the
[GitHub releases page](https://github.com/stinstinstin-bit/stinstudio/releases). Only binaries built by
the release workflow ([`.github/workflows/release.yml`](.github/workflows/release.yml)) from
this repository's source, on GitHub-hosted runners, are submitted for signing. Third-party
binaries are never signed with this certificate.

The macOS and Linux packages are not covered by this policy. Every package, on every system,
also carries a separate updater signature that the in-app updater checks (see
[docs/releasing.md](docs/releasing.md)).

## Team and roles

- Committers and reviewers: the [repository's maintainers](https://github.com/stinstinstin-bit/stinstudio/graphs/contributors)
  with write access. Changes from anyone
  without write access are reviewed in a pull request before they are merged.
- Approvers: the repository's owner. Every signing request is approved by hand
  in SignPath before anything is signed.

All team members use multi-factor authentication for GitHub and SignPath.

## Privacy

StinStudio does not collect telemetry and has no account. It connects to other systems only for:

- **Update checks.** Installed copies fetch `latest.json` from this repository's GitHub releases
  and, when a newer version is published, download it from there. Turn this off with
  Settings → Updates → **Update automatically**.
- **Downloads you start.** Sampled instruments, sample kits and the stem, chord and pitch models
  are downloaded from GitHub or Hugging Face when you choose to download them.
- **The free plugin list.** File → Get free plugins… fetches a list and pictures from GitHub, and a plugin when you install it.
- **Links you open.** Source code, release notes and issue links open in your browser. **Ask AI** opens the Claude or ChatGPT app with the text you were shown first.

Nothing about you, your projects or your audio is sent anywhere.

## Reporting

Report a signed binary that you think was not built from this repository, or any other misuse
of the certificate, in a [GitHub issue](https://github.com/stinstinstin-bit/stinstudio/issues) or to
[SignPath Foundation](https://signpath.org).
