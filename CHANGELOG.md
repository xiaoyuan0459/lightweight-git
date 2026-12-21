# Changelog

All notable changes to **Rebased Lite** are documented in this file.

## [0.2.0] - 2026-12-21

### Fixed

- Reject stale conflict resolutions and preserve externally staged files. Accept deletion only for a verified missing side of a conflict.
- Require a new confirmation after push authentication. Retain batch results and exclude unknown outcomes from retries.
- Show all batch commit paths, the full reset count with paged history, and the outgoing push count.
- Restore selection, parent, and date filter across repository switches. Ignore late Diff replies and support commit hash searches.
- Prevent a cleared repository session from returning on focus. Restore the default Node entry point for real-Git IPC tests.

### Added

- Windows installers use a localized directory chooser. Release packaging checks the NSIS directory page and the MSI folder selection controls.
- A feedback dialog opens the project or a prefilled bug form. The optional app-only trace covers up to three minutes. Local history no longer saves free-form summaries.
- Browse and create GitHub pull requests (including forks with an upstream remote, and syncing a fork with upstream) and same-project GitLab.com merge requests (including drafts). Page through reviews and read descriptions in the client.
- Manage Git account profiles and repository credentials in Settings: bind or switch an account per repository, test remote authentication, toggle HTTP path usage, and purge OS credentials.
- Switch the interface language between Simplified Chinese and English, with in-app toast notifications for operation results.

## [0.1.0] - 2026-12-18

Initial public standalone release of Rebased Lite (Tauri 2 + Vue 3 + TypeScript + Rust).

### Highlights

- **3-Pane Git Workspace**: Virtualized Canvas commit graph (`4,000`-commit bounded frontend session cap, search/branch/author filters, multi-tab log views, merge parent switching), commit file browser, and dual-pane / unified diffs with hunk and line-level selection.
- **Dual Commit Engine & Write Safety**:
  - Checkbox mode using an isolated temporary `GIT_INDEX_FILE` alongside explicit Git Stage mode.
  - Literal pathspecs (`GIT_LITERAL_PATHSPECS=1`) across staging, committing, stashing, shelving, and reverting (safely isolating names like `a[12].txt`).
  - Fingerprint verification covering HEAD OID, symbolic branch ref, staged index SHA-256, and content/worktree hashes (`stateFingerprint`) to block stale commits, resets, pushes (`--force-with-lease`), interactive rebases, and batch checkouts.
  - Durable SQLite recovery records (`PendingCommit`, `CommittedPendingIndexSync`, `HookRewroteTree`, `ExternalIndexChanged`) and separate `commit_done_push_failed` retry handling.
- **Multi-Repo Operations**:
  - 20-repo overview separating the active repository from SQLite-cached snapshots, up to 2 optional extra live watchers with replacement selection, branch-scoped drafts, Shelves (layered index + worktree patches), Stashes, and Changelists.
  - Per-repo preflighted Batch Fetch, Batch Checkout (with snapshot verification), Batch Commit (with changed file preview lists), and Batch Push.
- **Collaboration & Advanced Git**:
  - Merge, Rebase, Interactive Rebase (`pick` / `reword` / `squash` / `fixup` / `drop` + reorder), Cherry-pick, Revert, 3-way Conflict Editor, Tag management, File History, Block History, Blame, and Revision Comparison / Tree Browser.
  - Worktrees (add, lock/unlock, prune, remove), Submodules, Shallow unshallow, Sparse Checkout, `.git/info/exclude`, GPG config, and Git LFS (`ls-files`, `fetch`, `pull`, `prune`, untrusted guard).

### Interface & Tooling

- Refreshed the desktop interface with custom window chrome, theme-aware backgrounds, Reka UI primitives, local fonts, syntax highlighting, and a compact file tree.
- Frontend unit suite covers 15 Node tests across store integration (`tests/appStore.test.ts`) and utility (`tests/utils.test.ts`) scenarios.

### Release Infrastructure & Community

- GitHub Actions CI (`ci.yml`) runs frontend typecheck, tests and build, Rust `fmt`/`clippy`/workspace tests, and a Tauri release build on Windows, macOS, and Ubuntu, with pnpm and Rust build caches.
- Tag-driven release workflow (`release.yml`) builds Windows (NSIS / MSI), macOS arm64 + x64 (DMG), and Linux (DEB / RPM / AppImage) packages, stages versioned portable binaries, verifies the tag against `package.json`, `Cargo.toml`, and `tauri.conf.json`, and publishes a GitHub Release with notes extracted from this changelog.
- Open-source project infrastructure: issue/PR templates, contributing guide, security policy, code of conduct, CODEOWNERS, and font license files for the bundled Inter and JetBrains Mono families.

### Verification & Acceptance Summary (`0.1.0`)

- **Rust & IPC E2E (`cargo test --workspace`)**:
  - `git-core`: 2 unit tests + 24 integration tests (`collaboration`, `commit_experiments`, `deep_ops`, `invariants_and_bench`, `optional_ops`, `read_path`) + ignored `bench_hot_paths` passed.
  - `storage`: 5 unit/migration tests passed.
  - `workspace`: 10 unit/concurrency tests (including 20-repo × 100-switch stress) passed.
  - `rebased-lite` Tauri IPC E2E (`tests/desktop.e2e.mjs`): 23/23 real-Git IPC scenarios passed.
- **Frontend (`pnpm typecheck && pnpm test && pnpm build`)**: `vue-tsc --noEmit`, 15/15 Node tests (`tests/appStore.test.ts` + `tests/utils.test.ts`), and `vite build` passed.
- **Windows 20-Repo Full Memory Baseline** (Windows 10.0.26300 x64, WebView2 `158.0.4370.61`, `50,000`-commit active repo focused + 19 × `1,000`-commit snapshots, 60s settle + 120s 1 Hz sampling × 5 rounds):
  - All 5 rounds passed (`overallPass = true`), Private Working Set P95: **99.62–119.53 MiB** (≤ 200 MiB target).
- **Windows Release Artifacts**:
  - `rebased-lite.exe` (`12,252,672` bytes)
  - `Rebased Lite_0.1.0_x64-setup.exe` (`3,025,808` bytes, NSIS installer)
  - `Rebased Lite_0.1.0_x64_en-US.msi` (`4,284,416` bytes, MSI installer)
