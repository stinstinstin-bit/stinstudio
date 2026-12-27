# AGENTS.md

## Product and workflow

- StinStudio is a professional DAW. Solve the musician's actual problem; prefer a small complete feature over a broad shallow one. No placeholders, dead controls or disconnected mock UI.
- Before claiming an issue, check comments and open PRs; comment on the issue to avoid duplicate work.
- When an issue would benefit from a second opinion, you can ask CodeRabbit for a plan or targeted input in the issue thread. Keep the question open-ended; if the answer is vague, ask for exact code references, trade-offs, or tests. Verify suggestions against the current code and evidence rather than making assumptions about the model. CodeRabbit is optional and should not block progress.
- For substantial changes (workflow, DSP, API/model, integration, dependency, UX, architecture or performance), research first, define acceptance criteria, then implement autonomously. Ask only about unresolved, costly trade-offs requiring the user's judgment. Keep unrelated ideas out of the PR.
- Small fixes need local context, not market research. When unsure, treat the change as substantial.
- Prefer FL Studio interaction conventions where appropriate. Compare Ableton and relevant specialist tools; inspect FL Studio directly if available. Use official manuals, credible user feedback, technical sources and benchmarks as appropriate. Explain why a solution works, distinguish evidence from inference, and adapt rather than cargo-cult.
- [Nota](https://github.com/nota-daw/nota) ([docs](https://nota-daw.github.io/nota-docs/)) is a useful competitor reference. Its AGPL-3.0 source must not be copied or ported without an explicit licensing decision from the user.
- Keep research findings and links in chat unless a permanent artifact is requested.

## UI

- Use [Impeccable](https://impeccable.style/) for visual critique and polish when available. Check suggestions against StinStudio’s compact DAW layout, real project data and keyboard workflows. Keep feedback brief and respect reduced motion.
- Implement the same feature once across views. Share its component, labels, states, shortcuts and interaction model. Pass editor-specific data and capabilities as inputs. Verify changes in every consuming view.
- Reuse existing components, tokens, terminology and interaction patterns. Extend shared components instead of restyling or duplicating them locally.
- Every visible control must earn its space and work, or be disabled with a truthful explanation. Prefer useful visuals over decoration.
- Check discoverability, density, mouse/keyboard/focus, selection, drag, undo/redo, contrast and scaling; use realistic projects, long names and relevant empty/loading/error/disabled/partial states.
- Check every affected surface, not just the edited view. Verify shared behavior across Playlist, Piano Roll, Channel Rack and Mixer where applicable.
- For visual changes, capture the existing UI before editing, run the changed UI, exercise the actual workflow and inspect the result at realistic sizes. Include before/after screenshots in the PR; use a short recording for motion or gesture changes. If verification is blocked, report exactly what was not checked; do not claim visual verification.

## Architecture and performance

Read [architecture](docs/architecture.md) before cross-boundary changes.

- Rust owns project state and undo. UI writes through ops (`apply_ops`) and reads `state` events. Views use `ui/src/api/backend.ts`, not Tauri directly; keep `ui/src/api/mock.ts` behavior aligned. GUI and CLI share actions in `app/src/actions.rs`.
- Complete the relevant vertical slice: engine/DSP, IPC, TS contracts, mock, state, UI, persistence, tests and docs. Preserve unrelated changes and invariants.
- Prefer lazy, incremental, bounded work; virtualize expensive large collections. Cache only with explicit keys, invalidation, bounds and stale-result tests. Keep scans, decoding and file operations responsive.
- Measure critical paths and realistic worst cases. For hot UI paths, use `pnpm --dir ui perf --label before` and `pnpm --dir ui perf --label after` under comparable conditions, then `pnpm --dir ui perf:compare perf/results/before.json perf/results/after.json`; report the scenario and results. Do not optimize from intuition or move avoidable work into per-frame loops.
- Audio callback: no allocation, locks, blocking, I/O, logging, panics or unbounded work. Preserve deterministic, glitch-free behavior across sample rates and block sizes; smooth continuous parameters and handle discrete changes, bypass, graph swaps and teardown safely.
- For DSP changes, add objective measurements or deterministic signals where practical. For sound quality, also use audio-capable model evaluation if available and offer short MP3 renders for listening.

## Verification and PRs

- Define failure modes and acceptance criteria before implementation. Add regression tests for main behavior, relevant edges, failure paths and cache invalidation.
- Verify the real end-to-end workflow; use existing Playwright tests (`pnpm --dir ui test:e2e`) for relevant UI regressions.
- Run relevant gates from [CONTRIBUTING.md](CONTRIBUTING.md); run the full set for repository-wide or cross-boundary changes. Report failures and unrun checks explicitly.
- Update `site/docs/` in the same PR for user-facing workflow changes, including actual steps, menu names, shortcuts, limitations and examples; refresh affected visuals/navigation. Keep `FEATURES.md` current too: Ask AI sends its feature table to the assistant.
- PRs: describe what changed, why, verification and visual evidence when applicable. Back every claim about behavior, correctness or performance with a run of the real program, a test or a measurement; explicitly list unrun checks. AI attribution is the contributor's choice.
- Done means the complete workflow works with realistic data, relevant edges and appropriate performance, with no placeholder or integration gap.

## Documentation

Keep instructions short, actionable and current. Do not restate code, duplicate rules across files, or commit temporary research and implementation diaries. Link to the canonical source; load specialized guidance only when relevant.
