Plugins that ship inside the installer: StinStudio Demo Synth (crates/demo-synth), a small
polyphonic VST3 instrument. It is not in Git: `node scripts/build-demo-synth.mjs` builds it
and lays out "WAVE Demo Synth.vst3" here; the release workflow runs it before the build.
StinStudio scans this folder with every plugin list (no rescan needed). A build without it still
works: the Channel Rack then lists only the VST3 instruments installed on the computer.

macOS builds also ship free, open-source VST3 plugins (Dexed, JC303, OB-Xf, ZL, Dragonfly and
more): `scripts/fetch-bundled-plugins.sh` downloads the ones pinned in
`scripts/bundled-plugins.json`, checks each SHA-256 and copies their .vst3 bundles here. They
are not in Git either (see .gitignore); their licences are in THIRD_PARTY_NOTICES.md.
