# Code signing policy

StinStudio's packages are not signed with a certificate from Apple or Microsoft. The first time you
open it, macOS or Windows asks you to confirm; the steps are in the user guide. Download it only from
this repository's [releases page](https://github.com/stinstinstin-bit/stinstudio/releases).

Every package carries a separate updater signature that the in-app updater checks before it installs
anything (see [docs/releasing.md](docs/releasing.md)).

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

Report a package that you think was not built from this repository in a
[GitHub issue](https://github.com/stinstinstin-bit/stinstudio/issues).
