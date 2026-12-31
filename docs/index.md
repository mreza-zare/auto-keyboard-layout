# Documentation Index

Audience: project owner, contributors, and coding agents. Before starting any task, locate and read only the documents relevant to that task from this index.

**Status legend:** `current` (implemented reality right now) · `reference` (research record) · `planned` (approved design/plan, not yet implemented) · `completed` (finished implementation plan)

*(Each document has one clear responsibility so there is no overlap or unnecessary complexity. Phase 0 and the Phase 1 core are implemented; Phase 1 live 8-app QA is pending manual execution, and Phases 2 and 3 remain `planned`.)*

| Document | Status | When to read | Single responsibility |
| --- | :---: | --- | --- |
| [README.md](../README.md) | `current` | First look | Brief introduction, current status, portable install, and link to this map |
| [CHANGELOG.md](../CHANGELOG.md) | `current` | Checking releases and changes | Official release history (`v0.1.0` onward) |
| [AGENTS.md](../AGENTS.md) | `current` | Before any agent work | Documentation maintenance rules, license red lines, North-Star metrics, and latency budget |
| [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md) | `current` | Reviewing licenses and attributions | `HomiKey` MIT license text, `MIT`/`Apache-2.0` references, `BIP-0039`/`Hazm` notices, and `GPL-3.0` clean-room note |
| [data/LICENSE-DATA.md](../data/LICENSE-DATA.md) | `current` | Working with lexicon and model files | `CC BY-SA 4.0` documentation for `FrequencyWords`/OpenSubtitles data and the `include_bytes!` prohibition |
| [product.md](product.md) | `current` *(with planned sections)* | Product and UX decisions | Owner vision statement, Design Thinking, `frictionless` principles, 11-star ladder, 3-tier UX rules, shortcuts, and anti-goals |
| [architecture.md](architecture.md) | `current` *(Phase 0 & Phase 1 core implemented; Phases 2–3 planned)* | Technical, architectural, and phase work | Verified `EN × FA` collisions, word-boundary trap, 6-stage pipeline, crate layout, trust/error/license boundaries, why there is no `database.md`, and Phase 0–3 roadmap |
| [decisions.md](decisions.md) | `current` | Before changing key decisions | `ADR-001` through `ADR-009` with context, rationale, and consequences |
| [oss-research.md](oss-research.md) | `reference` | Component selection, license checks, and PRs | Code-level dissection of 11 open-source repos, Best-of-Breed matrix, and explicitly rejected items |
| [Phase 0 plan](superpowers/plans/2026-12-29-phase-0-groundwork-and-offline-sandbox.md) | `completed` | Phase 0 execution reference | 7 TDD tasks for workspace setup, dual Persian layouts, guards, corpus/collisions, and offline `akl` CLI |
| [Phase 1 plan](superpowers/plans/2026-12-30-phase-1-windows-core-and-safety.md) | `completed` | Phase 1 execution reference *(core implemented; live 8-app QA pending)* | 8 TDD tasks for `MIT` tech-term supplement, `engine`, `SeedTracker`, `platform-win`, `app-tray`, and `docs/operations.md` |
| [Phase 2 plan](superpowers/plans/2026-12-31-phase-2-context-disambiguation-and-enter-guard.md) | `planned` | Executing Phase 2 (context disambiguation, neural LMs & `Enter Guard`) | 10 TDD tasks for license audit, `PrefixTrie`, 3-class `CharGRU-LM`, `ContextGRU-LM`, subtoken splitting, back-correction, symmetric `layout_back`, mid-word detection + `re-eval origin`, and `Enter Guard` (`KeyClaims`/`token_seq`) |
| [operations.md](operations.md) | `current` | Installing, running, troubleshooting, and live Windows QA | Running `akl-tray.exe`, `CC BY-SA 4.0`/`MIT` data paths, shortcuts, UIPI, SmartScreen, app quirks, benchmark caveats, and 8-app QA checklist |

## Conditional Documents (Not Needed / Not Created)

- **`docs/database.md`:** **Not needed** (explained in [architecture.md](architecture.md#5-trust-error-license-boundaries-and-why-there-is-no-databasemd)).
