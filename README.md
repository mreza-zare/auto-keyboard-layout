# auto-keyboard-layout

Automatically detect and switch keyboard language while typing (**English ⇄ Persian** on Windows) — built for a frictionless, fast, privacy-first, and accurate bilingual typing experience.

> **Current Status (`v0.1.0` — Phase 1 Milestone):** **Phase 0 and the Phase 1 core (`akl-tray.exe`, `platform-win`, `engine`, `SeedTracker`, permissive `MIT` tech and Persian supplements, punctuation/parenthesis/guillemet conversion, hybrid EN+FA morphology & compound words, Electron/Gecko/Office/Canvas coverage, `Auto-Return`, `pwhint`, and `Tab` popup) are implemented and verified in Release** (`Rust: 94 passed, 1 ignored` · `Python: 5/5` · `Golden: 64/64` · `Zero-FP: 101/101` · `User-Regressions: 11/11` · `Scenarios: 57/57` · `Extra-Keys: 0` · `KeyGate: 0.068 µs` · `Detect: 1.492 µs`). Phases 2 and 3 (`Enter Guard`, `CharGRU-LM`/`ContextGRU-LM`, and `settings-ui`) are **`planned`**.

## Portable Installation & Usage

1. Download `auto-keyboard-layout-v0.1.0-windows-x86_64.zip` from [GitHub Releases](https://github.com/mreza-zare/auto-keyboard-layout/releases) and verify `SHA256SUMS.txt`.
2. Extract the archive and double-click `akl-tray.exe` (the `data\` folder sits next to the `.exe`, so no installer or `--dev-data` flag is needed).
3. At least one Persian keyboard layout (`ISIRI 9147 Standard` or `Persian Legacy`) must be installed in Windows.

## Building from Source & Development

```powershell
# Full tests, offline evaluation, benchmark, and Release binary build
cargo test --workspace --release
cargo run --release -p akl-cli -- eval
cargo run --release -p akl-cli -- test "of sghl ]x,vd salam docker ls 123"
cargo run --release -p akl-cli -- collisions --top 25
cargo run --release -p akl-cli -- bench --iters 200000
cargo build --release -p app-tray

# Run from the repository root using ./data/
.\target\release\akl-tray.exe --dev-data
```

## Documentation

Start here: **[docs/index.md](docs/index.md)**

- **[CHANGELOG.md](CHANGELOG.md)** — Official release history and per-version changes (`v0.1.0`)
- **[operations.md](docs/operations.md)** — Running `akl-tray.exe`, data-file licenses, shortcuts, UIPI/SmartScreen, benchmark caveats, and the 8-app live Windows QA checklist
- **[product.md](docs/product.md)** — 11-star experience compass, `frictionless` principles, UX rules, and non-goals
- **[architecture.md](docs/architecture.md)** — 6-stage pipeline, `EN × FA` collisions, workspace crate structure, and Phase 0–3 roadmap
- **[decisions.md](docs/decisions.md)** — Durable architecture & product decisions (`ADR-001` through `ADR-009`)
- **[oss-research.md](docs/oss-research.md)** — Code-level dissection of 11 open-source repositories and Best-of-Breed component selection

## License

- Project source code: `MIT OR Apache-2.0`
- `FrequencyWords`-derived frequency data: separately licensed under `CC BY-SA 4.0`.
