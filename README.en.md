# Lightweight Git

[![CI](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/ci.yml/badge.svg)](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/ci.yml)
[![Release](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/release.yml/badge.svg)](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/release.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE)

[简体中文](README.md) | English

Lightweight Git is a standalone desktop Git client built with Tauri 2, Vue 3, TypeScript, and Rust.
It keeps the classic 3-pane Git workflow and only refreshes the focused repository in full by default, so 20-repo workspaces stay within the 200 MiB memory budget.

Repository: <https://github.com/xiaoyuan0459/lightweight-git>

## Reference project

The layout, 3-pane workflow, and Git interaction habits of this project reference [Rebased](https://github.com/xiaoyuan0459/Rebased) (an IntelliJ-platform Git client; upstream project [DetachHead/rebased](https://github.com/DetachHead/rebased)). See [docs/README.md](docs/README.md) (Chinese) and the [Rebased action comparison](docs/reference-actions.md) (Chinese) for the requirements and feature mapping.

The UI and Git execution layer are implemented independently in TypeScript / Vue 3 + Rust. No source code from Rebased is reused, and the app does not depend on the IntelliJ platform or a JVM. The project used "Rebased Lite" as a temporary name during early development and was renamed to **Lightweight Git** in 0.2.1.

## Key capabilities

- **3-Pane Git Workspace**: Virtualized Canvas commit graph (multi-tab layouts, search & branch filters, merge parent switching), commit details & file browser, and dual-pane / unified diff views with hunk & line selection.
- **Dual Commit Modes & Write Safety**: Checkbox mode (isolated temporary `GIT_INDEX_FILE` + fingerprint verification + literal pathspecs) and explicit Git Stage mode, with durable SQLite recovery records, single-use operation plans, and amend / reword / fixup / uncommit / reset safety guards.
- **Multi-Repo Operations**: 20-repo overview with explicit active vs. snapshot states, up to 2 optional live file watchers with replacement selection, branch-isolated commit drafts, changelists, Shelves, Stashes, and per-repo preflighted batch fetch / checkout / commit / push.
- **Collaboration & Advanced Git**: 3-way conflict resolution, Merge, Rebase, Interactive Rebase (`pick` / `reword` / `squash` / `fixup` / `drop` + reorder), Cherry-pick, Revert, Tags, File/Block History, Blame, Worktrees, Submodules, Shallow unshallow, Sparse Checkout, `.git/info/exclude`, and Git LFS (`ls-files` / `fetch` / `pull` / `prune`).

## Previews and recovery

- The conflict editor verifies the selected file and unmerged index entries before applying a resolution. If another tool has changed the conflict, save any edits you need and reload the file. Resolve binary, non-UTF-8 and special-file conflicts with an external tool.
- After signing in, check the new push preview and confirm it again. A batch keeps the other repositories' results. Only confirmed failures can enter a retry preview. Check the remote separately when an outcome is unknown.
- Batch commits show the full set of paths. Checkbox mode in a batch covers all eligible changes in each selected repository. Reset previews show the total and load up to 200 commits per page. Push previews list up to 20 subjects and show the total.
- Clearing matching repository credentials removes that repository's account binding. It preserves the saved profile and other repositories' bindings.

## Hosted reviews

Open the review dialog in a trusted repository to browse or create [GitHub pull requests](https://docs.github.com/en/rest/pulls/pulls) or [GitLab.com merge requests](https://docs.gitlab.com/api/merge_requests/). The list supports status filters, paging, and plain text descriptions. Push the source branch before creating a review. GitHub supports a fork with an upstream remote. GitLab supports branches in the same project, including projects in nested groups. Use the browser link for approvals and merges.

## Workspace layout

- `crates/git-core`: System Git process runner (`GIT_LITERAL_PATHSPECS=1`), porcelain v2 status parser, paginated commit graph, capped diff reader, fingerprint verification, dual-mode commit engine, conflict/rebase/stash/remote/worktree/LFS operations.
- `crates/storage`: SQLite persistence in the app data directory with capped repository snapshots, branch-scoped drafts, Shelves, changelists, operation logs, and recovery records.
- `crates/workspace`: Priority-aware read scheduler (max 2 concurrent Git reads), per-repo write locks, max 2 live watchers, view-generation cancellation, single-use guarded plans, and memory-bounded log/diff caches.
- `src-tauri`: Thin Tauri 2 desktop shell, least-privilege capabilities, IPC commands, and real-Git desktop E2E harness.
- `src/`: Vue 3 + TypeScript + Vite UI (`stores/` split into `state`, `tabs`, `workspace`, `plans`).
- `tests/`: Vue store integration tests, frontend unit tests, and real-Git IPC scenarios (`desktop.e2e.mjs`). The IPC harness replaces the WebView transport with a test runtime.
- `scripts/`: Icon generator (`generate-icons.mjs`), 20-repo benchmark fixture generator (`generate-fixture.mjs`), and cross-platform memory benchmark runner (`measure-memory.mjs`).

## Downloads

Prebuilt Windows (NSIS / MSI), macOS (DMG) and Linux (DEB / AppImage) installers are available on the [Releases page](https://github.com/xiaoyuan0459/lightweight-git/releases). A portable binary is also attached to each release build.

On Windows, use the interactive setup wizard to choose the application folder. NSIS installs for the current user and offers a directory page. In the MSI wizard, select **Change** on the destination screen. Use a writable folder. Silent deployments and maintenance mode can skip this step.

> Starting with 0.2.1, the app name, executable, and installer identity are unified as Lightweight Git; release assets from 0.1.0 and 0.2.0 keep their original names.

## Reporting bugs

Open **Report a bug** from the toolbar or main menu, even when no repository is open. The dialog links to this project's repository and [bug form](https://github.com/xiaoyuan0459/lightweight-git/issues/new?template=bug_report.yml). The form opens in your browser with app, OS, CPU architecture and logical core range, Git and WebView information. Add reproduction steps, review the public issue and submit it yourself.

Reproduce the problem and regenerate the report within three minutes. The in-memory trace holds at most 512 recent app events from this process. It contains relative times, operation names, fixed result codes and durations. It excludes command arguments, raw error text, repository data, user identifiers, clipboard contents and operating system logs. Closing the app loses the trace.

Trace inclusion in the GitHub URL is off by default. If enabled, only the newest complete events that fit in the link are included. **Save trace** creates a new file under the app data directory's `diagnostics` folder. Select **Open log folder** to find it. Saved copies remain until you remove them. Local operation history is separate and is never exported.

## Prerequisites

- **System Git** (2.30+ recommended) on `PATH`
- **Node.js 22** & **pnpm 11** (`corepack enable && corepack prepare pnpm@11.0.9 --activate`)
- **Rust toolchain** (with `clippy` and `rustfmt`)
- **Platform WebView & Tauri prerequisites** (WebView2 on Windows, Xcode CLI tools on macOS, `libwebkit2gtk-4.1-dev` etc. on Linux — see [.github/workflows/ci.yml](.github/workflows/ci.yml))
- **Git LFS** (optional, required for LFS operations and the LFS E2E scenario)

## Development, testing & release build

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
git tag -a v0.2.1 -m "Lightweight Git 0.2.1"
git push origin v0.2.1
```

The `Release Build & Publish` workflow verifies that the tag matches the project version, builds installers on Windows, macOS (arm64 + x64), and Linux, and publishes the GitHub Release with versioned installers, portable binaries, and release notes from `CHANGELOG.md`. Manual `workflow_dispatch` runs build and upload installers as workflow artifacts without publishing a release.

## Memory benchmark

Generate the 20-repo full-profile fixture and measure 5-round idle memory (see [docs/m0-windows-baseline.md](docs/m0-windows-baseline.md)):

```sh
node scripts/generate-fixture.mjs --profile full --out .bench-fixture
node scripts/measure-memory.mjs --bin target/release/lightweight-git.exe --mode 20-repos --repos-file .bench-fixture/repos.txt --visit-all --settle 60 --duration 120 --rounds 5 --out .bench-output
```

## Documentation & community

- [Requirements and engineering notes](docs/README.md) (Chinese): scope, delivery stages, verification protocols, and reference boundaries.
- [Contributing guide](CONTRIBUTING.md) (Chinese) and [Code of conduct](CODE_OF_CONDUCT.md).
- [Security policy](SECURITY.md) (Chinese): please report vulnerabilities privately.
- [Changelog](CHANGELOG.md) (Chinese) and [release notes](https://github.com/xiaoyuan0459/lightweight-git/releases).

## License

Licensed under the [Apache License 2.0](LICENSE). Bundled Inter and JetBrains Mono fonts are distributed under the SIL Open Font License 1.1; see the `OFL.txt` files next to each font family in `src/assets/fonts/`.
