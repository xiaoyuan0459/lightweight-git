# Lightweight Git（轻量 Git）

[![CI](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/ci.yml/badge.svg)](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/ci.yml)
[![Release](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/release.yml/badge.svg)](https://github.com/xiaoyuan0459/lightweight-git/actions/workflows/release.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE)

简体中文 | [English](README.en.md)

Lightweight Git（轻量 Git）是一个独立的桌面 Git 客户端，使用 Tauri 2、Vue 3、TypeScript 与 Rust 构建。
它沿用经典的三栏 Git 工作流，默认只对当前仓库进行完整刷新。20 仓库空闲内存目标为 200 MiB。

项目仓库：<https://github.com/xiaoyuan0459/lightweight-git>

## 参考项目

本项目的界面布局、三栏工作流与 Git 操作习惯参考了 [Rebased](https://github.com/xiaoyuan0459/Rebased)（基于 IntelliJ 平台的 Git 客户端，上游项目为 [DetachHead/rebased](https://github.com/DetachHead/rebased)）。

页面、交互与 Git 执行层均为独立实现（TypeScript / Vue 3 + Rust），不复用 Rebased 的源码，也不依赖 IntelliJ 平台或 JVM。项目早期曾使用“Rebased Lite”作为临时名称，自 0.2.1 起统一更名为 **Lightweight Git（轻量 Git）**。

## 主要特性

- **三栏 Git 工作区**：虚拟化 Canvas 提交图（多标签页布局、搜索与分支筛选、合并父提交切换）、提交详情与文件浏览、双栏 / 单栏差异视图，支持按代码块与逐行选择。
- **双提交模式与写入安全**：勾选模式（隔离的临时 `GIT_INDEX_FILE` + 指纹校验 + 字面量 pathspec）与显式 Git 暂存区模式，配合 SQLite 持久化恢复记录、一次性操作计划和 amend / reword / fixup / uncommit / reset 安全保护。
- **多仓库操作**：20 仓库总览，明确区分活动仓库与快照状态；最多 2 个可选的实时文件监视器（可替换选择）、按分支隔离的提交草稿、变更列表、搁置（Shelves）、储藏（Stashes），以及逐仓预检的批量获取 / 检出 / 提交 / 推送。
- **协作与进阶 Git**：三方冲突解决、合并、变基、交互式变基（`pick` / `reword` / `squash` / `fixup` / `drop` + 排序）、拣选（Cherry-pick）、还原（Revert）、标签、文件 / 代码块历史、逐行追溯（Blame）、工作树、子模块、浅克隆补全、稀疏检出、`.git/info/exclude` 与 Git LFS（`ls-files` / `fetch` / `pull` / `prune`）。

## 操作快捷键

按 **F1** 或打开**设置 → 快捷键**，可按操作名或按键搜索、改键和恢复默认值。菜单和按钮提示会同步更新。下表列出 Windows 和 Linux 的常用默认键，macOS 请查看应用内的对应按键。

| 操作 | 快捷键 |
| --- | --- |
| 打开仓库、切换仓库、选择分支 | `Ctrl+O`、`Ctrl+E`、`Ctrl+B` |
| 本地刷新、获取远程更新、预览快进更新 | `F5`、`Ctrl+Shift+F`、`Ctrl+T` |
| 聚焦变更文件列表、填写提交说明 | `Alt+0`、`Ctrl+K` |
| 预览提交、预览提交并推送、预览推送 | `Ctrl+Enter`、`Ctrl+Shift+Enter`、`Ctrl+Shift+K` |
| 查看差异、搜索、定位提交或分支 | `Ctrl+D`、`Ctrl+F`、`Ctrl+G` |
| 上一个 / 下一个文件、代码块、搜索结果 | `Alt+Shift+←/→`、`Shift+F7` / `F7`、`Shift+F3` / `F3` |
| 多仓库总览、主日志、操作日志控制台 | `Alt+1`、`Alt+9`、`Alt+4` |
| 上一个 / 下一个标签、关闭当前标签 | `Ctrl+Shift+Tab` / `Ctrl+Tab`、`Ctrl+W` |

在变更列表中，用 ↑ / ↓ 移动，按 Enter 查看差异。勾选模式用空格切换勾选。索引区模式下，`Alt+S` 和 `Alt+U` 会直接将焦点所在的单个文件加入或移出 Git 索引。

在多仓库总览中，先勾选仓库，再用 `Ctrl+Shift+F`、`Ctrl+B`、`Ctrl+K` 或 `Ctrl+Shift+K` 打开批量获取、检出、提交或推送的表单或预览。按 Esc 优先关闭当前弹层或搜索栏。

**冲突编辑器优先处理按键。** 在 Windows 的冲突编辑区内，`Ctrl+Shift+K` 会删除当前行，可用 `Ctrl+Z` 撤销。要打开推送预览，请先将焦点移出编辑器。

## 预览与恢复

- 文件暂存删除或重命名后，如果原路径又出现新文件，请先移走新文件或取消暂存，再搁置或勾选提交。工作区回滚与硬重置也会检查阻碍文件恢复的目录，避免误删目录中的本地文件。
- 储藏记录的编号可能随其他工具的操作变化。应用、弹出或删除时若提示记录已变化，请刷新列表并重新选择。批量提交显示“已提交，待核对”时，打开对应仓库检查提交和索引，处理恢复记录后再发起批量提交。
- 冲突编辑器在应用解决方案前会校验所选文件和未合并的索引条目。若其他工具改动了冲突，请先保存所需编辑并重新加载文件。二进制、非 UTF-8 与特殊文件冲突请使用外部工具解决。
- 登录后需检查新的推送预览并再次确认。批量操作会保留其他仓库的结果；只有已确认失败的条目才能进入重试预览，结果未知时请单独检查远端。
- 批量提交会显示完整的路径集合；批量中的勾选模式覆盖每个所选仓库的全部可提交变更。重置预览会显示总数并每页最多加载 200 个提交；推送预览最多列出 20 条提交主题并显示总数。
- 清除匹配的仓库凭据会解除该仓库的账号绑定，但保留已保存的配置档案和其他仓库的绑定。

## 托管平台评审

在受信任的仓库中打开评审对话框，可浏览或创建 [GitHub Pull Request](https://docs.github.com/en/rest/pulls/pulls) 或 [GitLab.com Merge Request](https://docs.gitlab.com/api/merge_requests/)。列表支持状态筛选、分页与纯文本描述。创建评审前请先推送源分支。GitHub 支持带 upstream 远端的 fork；GitLab 支持同一项目内的分支，包括嵌套群组中的项目。批准与合并请使用浏览器链接完成。

## 下载与安装

预构建的 Windows（NSIS / MSI）、macOS（DMG）与 Linux（DEB / AppImage）安装包可在 [Releases 页面](https://github.com/xiaoyuan0459/lightweight-git/releases)下载，每次发布同时附带便携版二进制。

在 Windows 上，请使用交互式安装向导选择应用目录。NSIS 为当前用户安装并提供目录选择页；MSI 向导请在目标位置页面点击**更改**并选择可写目录。静默部署与维护模式可以跳过此步骤。

在 Windows 上，只要安装目录或便携二进制所在目录可写，应用数据（`state.sqlite3`、`credentials.vault`、`diagnostics/` 与 `webview/` 缓存）就会直接保存在程序目录旁边的 `<install_dir>\data` 中；对于从旧版 `%APPDATA%` 升级的发行版，首次启动会自动将旧数据一次性迁移到 `<install_dir>\data`。若程序安装在只读目录（例如 `Program Files`），应用会自动回退到 `%APPDATA%`；也可以通过环境变量 `LIGHTWEIGHT_GIT_DATA_DIR` 显式指定数据目录。

在 **设置 → 账户与凭证** 中，除了使用系统 Git `credential.helper`，还可以启用跨平台**软件自带加密保险库**：由用户自行设置加密密码（`Argon2id + AES-256-GCM`），按账户独立加密保存在 `<data_dir>/credentials.vault` 中，彻底隔离同一 IP（含端口）下的多个项目，并支持修改加密密码与导出/跨设备导入 `.lgvault` 加密凭证文件（导入后仍需输入加密密码解锁方可使用）。

多个实例共用保险库时，可分别保存不同账户。若另一实例已更改同一账户或加密密码，请锁定并重新解锁保险库，核对最新信息后再编辑。

Windows NSIS 卸载时，即使勾选删除应用数据，也会保留安装前已有且没有本应用标记的 `data` 目录。对于安装程序新建并标记的目录，仅清理应用数据库、保险库、诊断文件和 WebView 缓存。旧版或便携版用户如需彻底清理，请在卸载后检查剩余文件。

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

## 本地开发

安装[所需依赖](#环境要求)后，运行 `pnpm install --frozen-lockfile` 和 `pnpm tauri dev`。检查项见 [CI](.github/workflows/ci.yml)，安装包构建与发布见 [Release](.github/workflows/release.yml)。

运行 `pnpm test` 检查快捷键分发、冲突和输入保护。Windows 上执行 `pnpm tauri build --no-bundle` 后，可用装有 Playwright 的 Python 3.11 或更新版本运行 `python tests/shortcuts.windows.py`。测试使用临时 Git 仓库和独立 WebView2 配置，检查重启后的改键、提交预览和单文件索引操作。

## 内存基准

运行 `pnpm tauri build --no-bundle`，首次在空目录生成夹具用 `pnpm bench:fixture --profile full`，随后运行 `pnpm bench:verify`。可对照 [Windows 历史测量](tests/fixtures/windows-memory.json)。

发布测量结果前，人工核对可见窗口中加载的工作区和系统 WebView 进程归属。

## 文档与社区

- [贡献指南](CONTRIBUTING.md) 与 [行为准则](CODE_OF_CONDUCT.md)。
- [安全策略](SECURITY.md)：请通过私密渠道报告漏洞。
- [更新日志](CHANGELOG.md) 与 [GitHub Releases](https://github.com/xiaoyuan0459/lightweight-git/releases)。

## 许可证

本项目基于 [Apache License 2.0](LICENSE) 许可。随应用分发的 Inter 与 JetBrains Mono 字体采用 SIL Open Font License 1.1，详见 `src/assets/fonts/` 下各字体目录中的 `OFL.txt`。
