# Lightweight Git（轻量 Git）

[![CI](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/ci.yml/badge.svg)](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/ci.yml)
[![Release](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/release.yml/badge.svg)](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/release.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE)

简体中文 | [English](README.en.md)

Lightweight Git（轻量 Git）是一个独立的桌面 Git 客户端，使用 Tauri 2、Vue 3、TypeScript 与 Rust 构建。
它沿用经典的三栏 Git 工作流，默认只让当前聚焦的仓库保持完整刷新，使 20 个仓库同时打开时的内存占用控制在 200 MiB 以内。

项目仓库：<https://github.com/xiaoyuan0459/lightweight-git>

## 参考项目

本项目的界面布局、三栏工作流与 Git 操作习惯参考了 [Rebased](https://github.com/xiaoyuan0459/Rebased)（基于 IntelliJ 平台的 Git 客户端，上游项目为 [DetachHead/rebased](https://github.com/DetachHead/rebased)）。需求梳理与功能对照见 [docs/README.md](docs/README.md) 与 [Rebased 操作对照表](docs/reference-actions.md)。

页面、交互与 Git 执行层均为独立实现（TypeScript / Vue 3 + Rust），不复用 Rebased 的源码，也不依赖 IntelliJ 平台或 JVM。项目早期曾使用“Rebased Lite”作为临时名称，自 0.2.1 起统一更名为 **Lightweight Git（轻量 Git）**。

## 主要特性

- **三栏 Git 工作区**：虚拟化 Canvas 提交图（多标签页布局、搜索与分支筛选、合并父提交切换）、提交详情与文件浏览、双栏 / 单栏差异视图，支持按代码块与逐行选择。
- **双提交模式与写入安全**：勾选模式（隔离的临时 `GIT_INDEX_FILE` + 指纹校验 + 字面量 pathspec）与显式 Git 暂存区模式，配合 SQLite 持久化恢复记录、一次性操作计划和 amend / reword / fixup / uncommit / reset 安全保护。
- **多仓库操作**：20 仓库总览，明确区分活动仓库与快照状态；最多 2 个可选的实时文件监视器（可替换选择）、按分支隔离的提交草稿、变更列表、搁置（Shelves）、储藏（Stashes），以及逐仓预检的批量获取 / 检出 / 提交 / 推送。
- **协作与进阶 Git**：三方冲突解决、合并、变基、交互式变基（`pick` / `reword` / `squash` / `fixup` / `drop` + 排序）、拣选（Cherry-pick）、还原（Revert）、标签、文件 / 代码块历史、逐行追溯（Blame）、工作树、子模块、浅克隆补全、稀疏检出、`.git/info/exclude` 与 Git LFS（`ls-files` / `fetch` / `pull` / `prune`）。

## 预览与恢复

- 冲突编辑器在应用解决方案前会校验所选文件和未合并的索引条目。若其他工具改动了冲突，请先保存所需编辑并重新加载文件。二进制、非 UTF-8 与特殊文件冲突请使用外部工具解决。
- 登录后需检查新的推送预览并再次确认。批量操作会保留其他仓库的结果；只有已确认失败的条目才能进入重试预览，结果未知时请单独检查远端。
- 批量提交会显示完整的路径集合；批量中的勾选模式覆盖每个所选仓库的全部可提交变更。重置预览会显示总数并每页最多加载 200 个提交；推送预览最多列出 20 条提交主题并显示总数。
- 清除匹配的仓库凭据会解除该仓库的账号绑定，但保留已保存的配置档案和其他仓库的绑定。

## 托管平台评审

在受信任的仓库中打开评审对话框，可浏览或创建 [GitHub Pull Request](https://docs.github.com/en/rest/pulls/pulls) 或 [GitLab.com Merge Request](https://docs.gitlab.com/api/merge_requests/)。列表支持状态筛选、分页与纯文本描述。创建评审前请先推送源分支。GitHub 支持带 upstream 远端的 fork；GitLab 支持同一项目内的分支，包括嵌套群组中的项目。批准与合并请使用浏览器链接完成。

## 目录结构

- `crates/git-core`：系统 Git 进程执行器（`GIT_LITERAL_PATHSPECS=1`）、porcelain v2 状态解析、分页提交图、带容量上限的差异读取、指纹校验、双模式提交引擎，以及冲突 / 变基 / 储藏 / 远端 / 工作树 / LFS 操作。
- `crates/storage`：位于应用数据目录的 SQLite 持久化层，保存有容量上限的仓库快照、按分支隔离的草稿、搁置、变更列表、操作日志与恢复记录。
- `crates/workspace`：带优先级的读取调度器（最多 2 个并发 Git 读操作）、逐仓库写锁、最多 2 个实时监视器、视图代际取消、一次性受保护计划，以及内存有界的日志 / 差异缓存。
- `src-tauri`：轻量 Tauri 2 桌面外壳、最小权限 capability、IPC 命令，以及基于真实 Git 的桌面端到端测试框架。
- `src/`：Vue 3 + TypeScript + Vite 界面（`stores/` 拆分为 `state`、`tabs`、`workspace`、`plans`）。
- `tests/`：Vue 状态集成测试、前端单元测试与真实 Git 的 IPC 场景测试（`desktop.e2e.mjs`）；IPC 测试用测试运行时替换 WebView 传输层。
- `scripts/`：图标生成（`generate-icons.mjs`）、20 仓库基准夹具生成（`generate-fixture.mjs`）与跨平台内存基准脚本（`measure-memory.mjs`）。

## 下载与安装

预构建的 Windows（NSIS / MSI）、macOS（DMG）与 Linux（DEB / AppImage）安装包可在 [Releases 页面](https://github.com/xiaoyuan0459/lightweight-git/releases)下载，每次发布同时附带便携版二进制。

在 Windows 上，请使用交互式安装向导选择应用目录。NSIS 为当前用户安装并提供目录选择页；MSI 向导请在目标位置页面点击**更改**并选择可写目录。静默部署与维护模式可以跳过此步骤。

> 0.2.1 起应用名称、可执行文件与安装包标识统一为 Lightweight Git；0.1.0 与 0.2.0 的发布资产仍保留原名称。

## 问题反馈

即使没有打开任何仓库，也可以通过工具栏或主菜单的**问题反馈**打开对话框。对话框会链接到本项目的仓库与[缺陷报告表单](https://github.com/xiaoyuan0459/lightweight-git/issues/new?template=bug_report.yml)；表单会在浏览器中预填应用、操作系统、CPU 架构与逻辑核心区间、Git 与 WebView 信息，请补充复现步骤、检查公开内容后自行提交。

请在复现问题后三分钟内重新生成报告。内存中的跟踪记录最多保留当前进程最近 512 条应用事件，包含相对时间、操作名称、固定结果码与耗时，不包含命令参数、原始错误文本、仓库数据、用户标识、剪贴板内容与操作系统日志。关闭应用后记录即丢失。

默认不把跟踪记录放入 GitHub 链接；如手动开启，只会附带能放进链接的最新完整事件。**保存日志**会在应用数据目录的 `diagnostics` 文件夹下新建文件，**打开日志文件夹**可定位该文件。保存的副本会一直保留，直到手动删除。本地操作历史独立保存，不会被导出。

## 环境要求

- **系统 Git**（建议 2.30+），可在 `PATH` 中直接调用
- **Node.js 22** 与 **pnpm 11**（`corepack enable && corepack prepare pnpm@11.0.9 --activate`）
- **Rust 工具链**（包含 `clippy` 与 `rustfmt`）
- **平台 WebView 与 Tauri 依赖**（Windows 需 WebView2，macOS 需 Xcode CLI tools，Linux 需 `libwebkit2gtk-4.1-dev` 等，参见 [.github/workflows/ci.yml](.github/workflows/ci.yml)）
- **Git LFS**（可选，LFS 相关操作与 LFS 端到端场景需要）

## 开发、测试与发布构建

在仓库根目录执行：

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

构建发布二进制与平台安装包：

```sh
pnpm tauri build --no-bundle   # 仅便携二进制
pnpm tauri build               # 二进制 + 各平台安装包（NSIS/MSI/DMG/DEB/AppImage）
```

## 发布流程

发布由标签驱动。先更新 `package.json`、`Cargo.toml`（`[workspace.package]`）与 `src-tauri/tauri.conf.json` 中的版本号，在 `CHANGELOG.md` 添加对应章节，然后推送版本标签：

```sh
git tag -a v0.2.1 -m "Lightweight Git 0.2.1"
git push origin v0.2.1
```

`Release Build & Publish` 工作流会校验标签与项目版本一致，在 Windows、macOS（arm64 + x64）与 Linux 上构建安装包，并把带版本号的安装包、便携二进制和取自 `CHANGELOG.md` 的发布说明发布到 GitHub Release。手动 `workflow_dispatch` 只构建并上传工作流产物，不发布 Release。

## 内存基准

生成 20 仓库完整夹具并测量 5 轮空闲内存（详见 [docs/m0-windows-baseline.md](docs/m0-windows-baseline.md)）：

```sh
node scripts/generate-fixture.mjs --profile full --out .bench-fixture
node scripts/measure-memory.mjs --bin target/release/lightweight-git.exe --mode 20-repos --repos-file .bench-fixture/repos.txt --visit-all --settle 60 --duration 120 --rounds 5 --out .bench-output
```

## 文档与社区

- [需求与开发方案](docs/README.md)：范围、交付阶段、验收协议与参考边界。
- [贡献指南](CONTRIBUTING.md) 与 [行为准则](CODE_OF_CONDUCT.md)。
- [安全策略](SECURITY.md)：请通过私密渠道报告漏洞。
- [更新日志](CHANGELOG.md) 与 [GitHub Releases](https://github.com/xiaoyuan0459/lightweight-git/releases)。

## 许可证

本项目基于 [Apache License 2.0](LICENSE) 许可。随应用分发的 Inter 与 JetBrains Mono 字体采用 SIL Open Font License 1.1，详见 `src/assets/fonts/` 下各字体目录中的 `OFL.txt`。
