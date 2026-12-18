# Rebased Lite

[![CI](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/ci.yml/badge.svg)](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/ci.yml)
[![Release](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/release.yml/badge.svg)](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/release.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE)

Standalone lightweight Git desktop client built with Tauri 2, Vue 3, TypeScript, and Rust.
It preserves the classic 3-pane Rebased Git workflow while keeping only the focused repository active by default so 20-repo workspaces stay within the 200 MiB memory budget.

Repository: <https://github.com/xiaoyuan0459/lightweight-git>

## Key Capabilities

- **3-Pane Git Workspace**: Virtualized Canvas commit graph (multi-tab layouts, search & branch filters, merge parent switching), commit details & file browser, and dual-pane / unified diff views with hunk & line selection.
- **Dual Commit Modes & Write Safety**: Checkbox mode (isolated temporary `GIT_INDEX_FILE` + fingerprint verification + literal pathspecs) and explicit Git Stage mode, with durable SQLite recovery records, single-use operation plans, and amend / reword / fixup / uncommit / reset safety guards.
- **Multi-Repo Operations**: 20-repo overview with explicit active vs. snapshot states, up to 2 optional live file watchers with replacement selection, branch-isolated commit drafts, changelists, Shelves, Stashes, and per-repo preflighted batch fetch / checkout / commit / push.
- **Collaboration & Advanced Git**: 3-way conflict resolution, Merge, Rebase, Interactive Rebase (`pick` / `reword` / `squash` / `fixup` / `drop` + reorder), Cherry-pick, Revert, Tags, File/Block History, Blame, Worktrees, Submodules, Shallow unshallow, Sparse Checkout, `.git/info/exclude`, and Git LFS (`ls-files` / `fetch` / `pull` / `prune`).

## Workspace Layout

- `crates/git-core`: System Git process runner (`GIT_LITERAL_PATHSPECS=1`), porcelain v2 status parser, paginated commit graph, capped diff reader, fingerprint verification, dual-mode commit engine, conflict/rebase/stash/remote/worktree/LFS operations.
- `crates/storage`: SQLite persistence in the app data directory with capped repository snapshots, branch-scoped drafts, Shelves, changelists, operation logs, and recovery records.
- `crates/workspace`: Priority-aware read scheduler (max 2 concurrent Git reads), per-repo write locks, max 2 live watchers, view-generation cancellation, single-use guarded plans, and memory-bounded log/diff caches.
- `src-tauri`: Thin Tauri 2 desktop shell, least-privilege capabilities, IPC commands, and real-Git desktop E2E harness.
- `src/`: Vue 3 + TypeScript + Vite UI (`stores/` split into `state`, `tabs`, `workspace`, `plans`).
- `tests/`: Vue store integration tests (`appStore.test.ts`), frontend unit tests (`utils.test.ts`), and 23 real-Git IPC E2E scenarios (`desktop.e2e.mjs`).
- `scripts/`: Icon generator (`generate-icons.mjs`), 20-repo benchmark fixture generator (`generate-fixture.mjs`), and cross-platform memory benchmark runner (`measure-memory.mjs`).

## Downloads

Prebuilt Windows (NSIS / MSI), macOS (DMG) and Linux (DEB / AppImage) installers are available on the [Releases page](https://github.com/xiaoyuan0459/lightweight-git/releases). A portable binary is also attached to each release build.

## Prerequisites

- **System Git** (2.30+ recommended) on `PATH`
- **Node.js 22** & **pnpm 11** (`corepack enable && corepack prepare pnpm@11.0.9 --activate`)
- **Rust toolchain** (with `clippy` and `rustfmt`)
- **Platform WebView & Tauri prerequisites** (WebView2 on Windows, Xcode CLI tools on macOS, `libwebkit2gtk-4.1-dev` etc. on Linux — see [.github/workflows/ci.yml](.github/workflows/ci.yml))
- **Git LFS** (optional, required for LFS operations and the LFS E2E scenario)

## Development, Testing & Release Build

Run inside the repository root:

```sh
pnpm install --frozen-lockfile
pnpm typecheck
pnpm test
pnpm build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm tauri dev
```

Build release binary and platform installers:

```sh
pnpm tauri build --no-bundle   # portable binary only
pnpm tauri build               # binary + OS installers (NSIS/MSI/DMG/DEB/AppImage)
```

## Releasing

Releases are tag-driven. Update the version in `package.json`, `Cargo.toml` (`[workspace.package]`), and `src-tauri/tauri.conf.json`, add the matching section to `CHANGELOG.md`, then push a version tag:

```sh
git tag -a v0.1.0 -m "Rebased Lite 0.1.0"
git push origin v0.1.0
```

The `Release Build & Publish` workflow verifies that the tag matches the project version, builds installers on Windows, macOS (arm64 + x64), and Linux, and publishes the GitHub Release with versioned installers, portable binaries, and release notes from `CHANGELOG.md`. Manual `workflow_dispatch` runs build and upload installers as workflow artifacts without publishing a release.

## Memory Benchmark

Generate the 20-repo full-profile fixture and measure 5-round idle memory (see [docs/m0-windows-baseline.md](docs/m0-windows-baseline.md)):

```sh
node scripts/generate-fixture.mjs --profile full --out .bench-fixture
node scripts/measure-memory.mjs --bin target/release/rebased-lite.exe --mode 20-repos --repos-file .bench-fixture/repos.txt --visit-all --settle 60 --duration 120 --rounds 5 --out .bench-output
```

## Documentation & Community

- [Requirements and engineering notes](docs/README.md) (Chinese): scope, delivery stages and verification protocols.
- [Contributing guide](CONTRIBUTING.md) and [Code of conduct](CODE_OF_CONDUCT.md).
- [Security policy](SECURITY.md): please report vulnerabilities privately.
- [Changelog](CHANGELOG.md) and [release notes](https://github.com/xiaoyuan0459/lightweight-git/releases).

## License

Licensed under the [Apache License 2.0](LICENSE). Bundled Inter and JetBrains Mono fonts are distributed under the SIL Open Font License 1.1; see the `OFL.txt` files next to each font family in `src/assets/fonts/`.
