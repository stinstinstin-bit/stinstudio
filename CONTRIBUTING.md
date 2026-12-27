# Contributing to StinStudio

Thanks for helping. Pull requests are welcome.

## Opening a pull request

1. Fork the repo and branch from `main`.
2. Keep one change per PR. Small PRs get merged faster.
3. For a new feature or a larger change, open an issue first so we can agree on the direction.
4. Describe what changed, why, and how you verified it. For UI changes, include before/after screenshots; for gestures or animation, include a short recording. Run the changed workflow and disclose any verification gaps.
5. Run the relevant checks below (all for cross-boundary changes).

An automated review from CodeRabbit appears on your PR. Treat it as suggestions; the maintainer
decides what gets merged. Comment `@coderabbitai review` to re-run it after you push changes.

## Building and testing

See [BUILDING.md](BUILDING.md) for prerequisites. Before you push, run the checks relevant to your change (all for repository-wide or cross-boundary changes):

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
pnpm --dir ui test
pnpm --dir ui build
pnpm --dir ui test:e2e
```

For Playwright, install UI dependencies and Chromium first (`pnpm --dir ui exec playwright install chromium`; add `--with-deps` on Linux if system dependencies are missing).

Tip: for a clean one-off full run, `CARGO_INCREMENTAL=0 cargo test --workspace` can be faster and leaves `target/` tens of GB smaller, since no incremental caches are written. If you have a warm incremental cache from recent workspace edits, the plain command may reuse it and be faster — setting the variable neither reuses nor removes an existing cache.

[`docs/architecture.md`](docs/architecture.md) explains how the engine, UI and CLI fit together.
[`AGENTS.md`](AGENTS.md) holds the project's quality bar and applies to AI coding agents too.

## License

StinStudio is licensed under [AGPL-3.0-only](LICENSE). By opening a pull request, you agree that your
contribution is licensed under the same terms.
