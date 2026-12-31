# Project instructions & documentation

This repository maintains its living documentation through [docs/index.md](docs/index.md).

## Before starting work

1. Read [docs/index.md](docs/index.md) and only the sources relevant to your task (product, architecture, decisions, specialized specs, or active plan).
2. Inspect actual code, tests, data, and configs before asserting current behavior. Distinguish clearly between **current** implemented state, **approved decisions**, **planned** initiatives, and **historical** records.

## After a meaningful change

1. Assess documentation impact: did product behavior, UX rules, architecture/module boundaries, privacy/data rules, durable rationale, or an initiative's status materially change?
2. Update only the affected authoritative document with the smallest accurate edit. Keep [docs/index.md](docs/index.md) complete whenever documents are added, renamed, removed, or change status.
3. If meaning did not change (e.g. an internal refactor preserving semantics), make no doc edit and report why.
4. Preserve existing decisions (add a successor ADR instead of overwriting history). Never record raw keystrokes, passwords, secrets, or personal data in docs or logs.

## Project-specific guardrails

- **License boundary:** Code is `MIT OR Apache-2.0`; `FrequencyWords`-derived data is separated under `CC BY-SA 4.0`. Never copy code, constants, or tables from `GPL-3.0` repositories (clean-room ideas only).
- **UX & performance bar:** Optimize for the smoothest, fastest, most accurate, fewest-error, and most frictionless bilingual (`EN ⇄ FA`) experience. Two North-Star metrics govern success: (1) **Errors & regressions → `0`** and (2) **Extra friction keys → `0`** (every key pressed beyond actual text characters — manual `Alt+Shift`/`Win+Space`, helper keys like `Tab`, `Shift+Backspace` undo, or retyping — is friction). Hot-path hook decisions stay `≤ 6.5 µs`; zero network calls or telemetry at runtime.
- **User bug regression & scenario archives:** Every user-reported bug or typing friction issue must be recorded in [data/user_bug_regressions.json](data/user_bug_regressions.json), and broader bilingual typing patterns/edge cases live in [data/typing_scenarios.json](data/typing_scenarios.json) — both enforced via automated regression tests (asserting exact output and `extra_keys_used <= max_extra_keys`) and kept green in `cargo test` and `akl eval`.
- **Language:** All repository documentation is written in English so coding agents and contributors can read and maintain it directly (keeping inline Persian words/phrases only where needed as `EN ⇄ FA` typing, orthography, or UI-title examples).
