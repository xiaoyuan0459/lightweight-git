# Rebased Lite

Standalone lightweight Git desktop client built with Tauri 2, Vue 3, TypeScript, and Rust.
It preserves the Rebased 3-pane workflow while activating only the focused repository by default.

## Workspace Layout

- `crates/git-core`: System Git process runner, porcelain v2 status parser, paginated commit graph, diff limits, fingerprint verification, dual-mode commit engine, and recovery checks.
- `crates/storage`: SQLite state storage in the app data directory with 32 KiB snapshot caps, branch-scoped drafts, and durable recovery records.
- `crates/workspace`: Priority-aware read scheduler (max 2 concurrent Git reads), per-repo write locks, max 2 live watchers, view generation cancellation, and single-use operation plans.
- `src-tauri`: Thin Tauri 2 desktop shell, least-privilege capabilities, and streaming IPC channels.
- `src/`: Vue 3 + TypeScript + Vite 3-pane interface with virtualized Canvas commit graph, split/unified Diff view, and multi-repo overview.
- `scripts/`: Icon generator (`generate-icons.mjs`), 20-repo fixture generator (`generate-fixture.mjs`), and cross-platform memory benchmark runner (`measure-memory.mjs`).

## Development Commands

Run inside `lightweight-git/`:

```sh
pnpm install
pnpm typecheck
pnpm test
pnpm build
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm tauri dev
```

Build release binary without installers:

```sh
pnpm tauri build --no-bundle
```

## Memory Benchmark

Generate the 20-repo fixture and measure idle memory over 5 rounds (see `../docs/lightweight-git/m0-windows-baseline.md` for verified Windows results):

```sh
node scripts/generate-fixture.mjs --profile full --out .bench-fixture
node scripts/measure-memory.mjs --bin target/release/rebased-lite.exe --mode 20-repos --repos-file .bench-fixture/repos.txt --visit-all --settle 60 --duration 120 --rounds 5
```
