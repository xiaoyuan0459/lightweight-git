# Lightweight Git

[![CI](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/ci.yml/badge.svg)](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/ci.yml)
[![Release](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/release.yml/badge.svg)](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/release.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE)

[简体中文](README.md) | English

Lightweight Git is a standalone desktop Git client built with Tauri 2, Vue 3, TypeScript, and Rust.
The 3-pane workspace fully refreshes only the focused repository by default. The idle memory target for 20 repositories is 200 MiB.

Repository: <https://github.com/xiaoyuan0459/lightweight-git>

## Reference project

The layout, 3-pane workflow, and Git interaction habits of this project reference [Rebased](https://github.com/xiaoyuan0459/Rebased) (an IntelliJ-platform Git client; upstream project [DetachHead/rebased](https://github.com/DetachHead/rebased)).

The UI and Git execution layer are implemented independently in TypeScript / Vue 3 + Rust. No source code from Rebased is reused, and the app does not depend on the IntelliJ platform or a JVM. The project used "Rebased Lite" as a temporary name during early development and was renamed to **Lightweight Git** in 0.2.1.

## Key capabilities

- **3-Pane Git Workspace**: Virtualized Canvas commit graph (multi-tab layouts, search & branch filters, merge parent switching), commit details & file browser, and dual-pane / unified diff views with hunk & line selection.
- **Dual Commit Modes & Write Safety**: Checkbox mode (isolated temporary `GIT_INDEX_FILE` + fingerprint verification + literal pathspecs) and explicit Git Stage mode, with durable SQLite recovery records, single-use operation plans, and amend / reword / fixup / uncommit / reset safety guards.
- **Multi-Repo Operations**: 20-repo overview with explicit active vs. snapshot states, up to 2 optional live file watchers with replacement selection, branch-isolated commit drafts, changelists, Shelves, Stashes, and per-repo preflighted batch fetch / checkout / commit / push.
- **Collaboration & Advanced Git**: 3-way conflict resolution, Merge, Rebase, Interactive Rebase (`pick` / `reword` / `squash` / `fixup` / `drop` + reorder), Cherry-pick, Revert, Tags, File/Block History, Blame, Worktrees, Submodules, Shallow unshallow, Sparse Checkout, `.git/info/exclude`, and Git LFS (`ls-files` / `fetch` / `pull` / `prune`).

## Keyboard shortcuts

Press **F1** or open **Settings → Shortcuts** to search by action or key, reassign a shortcut, or restore defaults. Menu and button hints follow your changes. The table shows common Windows and Linux defaults. On macOS, check the shortcuts in the app.

| Action | Shortcut |
| --- | --- |
| Open a repository, switch repositories, choose a branch | `Ctrl+O`, `Ctrl+E`, `Ctrl+B` |
| Refresh locally, fetch, preview a fast-forward update | `F5`, `Ctrl+Shift+F`, `Ctrl+T` |
| Focus changed files, edit the commit message | `Alt+0`, `Ctrl+K` |
| Preview a commit, commit and push, or push | `Ctrl+Enter`, `Ctrl+Shift+Enter`, `Ctrl+Shift+K` |
| Show a diff, search, go to a commit or branch | `Ctrl+D`, `Ctrl+F`, `Ctrl+G` |
| Previous / next file, hunk, search match | `Alt+Shift+←/→`, `Shift+F7` / `F7`, `Shift+F3` / `F3` |
| Repository overview, main log, operations console | `Alt+1`, `Alt+9`, `Alt+4` |
| Previous / next tab, close current tab | `Ctrl+Shift+Tab` / `Ctrl+Tab`, `Ctrl+W` |

In the changes list, use ↑ / ↓ to move and Enter to open a diff. Space toggles a checkbox. In staging mode, `Alt+S` and `Alt+U` directly stage or unstage the focused file in the Git index.

In the overview, select repositories first. Use `Ctrl+Shift+F`, `Ctrl+B`, `Ctrl+K` or `Ctrl+Shift+K` to open the batch fetch, checkout, commit or push form or preview. Esc dismisses the active overlay or search bar first.

**The conflict editor handles its own keys first.** On Windows, `Ctrl+Shift+K` deletes the current line in the editor. Press `Ctrl+Z` to undo. Move focus outside the editor before using the push preview shortcut.

## Previews and recovery

- If a new file occupies the original path of a staged deletion or rename, move the new file aside or unstage the change before shelving or committing it in checkbox mode. Revert and hard reset also check for directories that would obstruct a restored file.
- Stash numbers can change when another tool updates the list. If an apply, pop, or drop reports a change, refresh and select the entry again. When a batch commit needs review, open the repository, check the commit and index, and resolve its recovery record before another batch commit.
- The conflict editor verifies the selected file and unmerged index entries before applying a resolution. If another tool has changed the conflict, save any edits you need and reload the file. Resolve binary, non-UTF-8 and special-file conflicts with an external tool.
- After signing in, check the new push preview and confirm it again. A batch keeps the other repositories' results. Only confirmed failures can enter a retry preview. Check the remote separately when an outcome is unknown.
- Batch commits show the full set of paths. Checkbox mode in a batch covers all eligible changes in each selected repository. Reset previews show the total and load up to 200 commits per page. Push previews list up to 20 subjects and show the total.
- Clearing matching repository credentials removes that repository's account binding. It preserves the saved profile and other repositories' bindings.

## Hosted reviews

Open the review dialog in a trusted repository to browse or create [GitHub pull requests](https://docs.github.com/en/rest/pulls/pulls) or [GitLab.com merge requests](https://docs.gitlab.com/api/merge_requests/). The list supports status filters, paging, and plain text descriptions. Push the source branch before creating a review. GitHub supports a fork with an upstream remote. GitLab supports branches in the same project, including projects in nested groups. Use the browser link for approvals and merges.

## Downloads

Prebuilt Windows (NSIS / MSI), macOS (DMG) and Linux (DEB / AppImage) installers are available on the [Releases page](https://github.com/xiaoyuan0459/lightweight-git/releases). A portable binary is also attached to each release build.

On Windows, use the interactive setup wizard to choose the application folder. NSIS installs for the current user and offers a directory page. In the MSI wizard, select **Change** on the destination screen. Use a writable folder. Silent deployments and maintenance mode can skip this step.

On Windows, whenever the application directory is writable, runtime data (`state.sqlite3`, `credentials.vault`, `diagnostics/`, and the `webview/` cache) is stored alongside the executable in `<install_dir>\data`. Release builds also perform a safe, one-time migration from legacy `%APPDATA%` data on first launch. Read-only install locations (such as `Program Files`) automatically fall back to `%APPDATA%`, and setting `LIGHTWEIGHT_GIT_DATA_DIR` always overrides the data directory.

In **Settings → Accounts & Credentials**, alongside your system Git `credential.helper`, you can enable the cross-platform **Built-in Encrypted Vault**: encrypted with a user-defined password (`Argon2id + AES-256-GCM`) per account in `<data_dir>/credentials.vault` to isolate multiple projects on the same IP/port, with support for rotating the encryption password and exporting/importing `.lgvault` encrypted files across devices (requiring the encryption password to unlock before use).

> Starting with 0.2.1, the app name, executable, and installer identity are unified as Lightweight Git; release assets from 0.1.0 and 0.2.0 keep their original names.

Multiple instances can save different accounts in a shared vault. If another instance changed the same account or the vault password, lock and unlock the vault and review the latest information before editing again.

When you select data removal in the Windows NSIS uninstaller, it preserves pre-existing `data` directories without an application ownership marker. In directories created and marked by the installer, cleanup targets the application database, vault, diagnostic files and WebView cache. If you used an older or portable build, check for remaining files after uninstalling.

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

## Development

Install the [prerequisites](#prerequisites), then run `pnpm install --frozen-lockfile` and `pnpm tauri dev`. See the [CI checks](.github/workflows/ci.yml) and [release workflow](.github/workflows/release.yml).

Run `pnpm test` to check shortcut dispatch, conflicts and text input handling. On Windows, run `pnpm tauri build --no-bundle`, then `python tests/shortcuts.windows.py` with Python 3.11 or later and Playwright installed. The test uses a temporary Git repository and a separate WebView2 profile to check saved bindings after restart, commit previews and single-file staging.

## Memory benchmark

Run `pnpm tauri build --no-bundle`. Generate the full fixture once in an empty directory with `pnpm bench:fixture --profile full`, then run `pnpm bench:verify`. Compare the [historical Windows measurements](tests/fixtures/windows-memory.json).

Before publishing measurements, check the workspace loaded in the visible window and which WebView processes belong to the app.

## Documentation & community

- [Contributing guide](CONTRIBUTING.md) (Chinese) and [Code of conduct](CODE_OF_CONDUCT.md).
- [Security policy](SECURITY.md) (Chinese): please report vulnerabilities privately.
- [Changelog](CHANGELOG.md) (Chinese) and [release notes](https://github.com/xiaoyuan0459/lightweight-git/releases).

## License

Licensed under the [Apache License 2.0](LICENSE). Bundled Inter and JetBrains Mono fonts are distributed under the SIL Open Font License 1.1; see the `OFL.txt` files next to each font family in `src/assets/fonts/`.
