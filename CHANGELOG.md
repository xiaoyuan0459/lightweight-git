# 更新日志

**Lightweight Git（轻量 Git）** 的所有重要变更都记录在本文件中。

## [0.3.8] - 2026-12-27

- 保护暂存删除或重命名后重新创建的文件，阻止危险的搁置、勾选提交、回滚和硬重置。切换分支时避免把分支名当成文件路径。
- 应用、弹出和删除储藏前核对对象 ID。批量提交区分提交失败、已提交待核对和结果未知，避免重复提交。
- 保险库支持多实例协调写入，并拒绝覆盖同一账户的并发修改。Windows NSIS 卸载保留已有的未标记数据目录和无关文件。

## [0.3.5] - 2026-12-24

### 账户与凭据

- 新增可选的加密凭据保险库。可以在仅本次会话、系统凭据管理器和应用保险库之间选择，按仓库绑定账号，并在同一主机上区分不同项目。
- 支持锁定、解锁、更改主密码，以及通过 `.lgvault` 文件导出和导入凭据。请妥善保管主密码，导入时仍需要它。
- 在操作过程中解锁保险库后，会重新生成需要确认的推送或批量操作预览，方便再次核对目标。

### 数据目录与升级

- Windows 正式版会优先使用程序旁可写的 `data` 目录，首次升级时尝试迁移原有数据库、保险库和诊断文件。目录不可写时回退到系统应用数据目录。可通过 `LIGHTWEIGHT_GIT_DATA_DIR` 指定其他位置。
- 升级前建议备份应用数据。使用便携版时，移动程序请一并保留 `data` 目录。

### 交互与验收

- 按住提交预览快捷键时避免重复弹出预览，保留输入法组合期间的保护。
- 为提交模式切换、草稿恢复、桌面权限和前端命令增加回归检查。20 仓内存基准现在区分短测与正式验收，避免空轮次或不完整采样被判定为通过。

## [0.3.0] - 2026-12-22

### 新增

- **项目级提交身份与 Git 钩子管理**：支持读取、设置、清除当前仓库的 `user.name` / `user.email`，支持管理 `.git/hooks` 与 `core.hooksPath` 钩子脚本（启用、禁用、编辑、删除与模板填充），并在提交 / 推送流程提供 `--no-verify` 选项。
- **CodeMirror 6 三方冲突编辑器**：替换原纯文本编辑框，支持行号、`Ctrl+F` 查找、撤销重做、冲突块高亮、**上一处 / 下一处**跳转、按块 **采用左侧 / 采用右侧 / 保留双方 / 采用基线**，并加入 CRLF 换行保留与未清理冲突标记二次确认保护。
- **原版风格 Stash / 搁置分栏视图**：隐藏 `stash@{N}` 编号占位符并解析分支徽章与备注标题，选中后联动展示受影响文件目录树及文件级 / 组合 Diff 预览，底部提供 **应用 / 应用并删除 / 删除** 操作。
- **日志作者自动联想**：提交日志作者输入框支持联想本地仓库历史作者（名称、邮箱与提交次数）并转义特殊字符过滤。

### 优化与修复

- **性能与虚拟滚动**：使用 `@tanstack/vue-virtual` 虚拟化大文件 Diff（配合按可见行懒计算的语法高亮与词级对比缓存），同时虚拟化变更树、提交详情文件树、Blame 列表与组合差异视图，防止大改动卡顿。
- **向量图标与右键菜单体验**：全量切换为 IconPark 清晰矢量图标；补充可复用分支右键菜单，并拦截非输入/选区区域的 WebView2 原生右键菜单；修正设置页账号与凭证表单栅格错位及提交区信息图标排版。
- **操作摘要与中文术语**：合并、变基、Cherry-Pick、Stash、推送与受阻操作统一返回结构化中文摘要及处理引导；全站理顺 Stash（「暂存」）与 Stage（「索引区 / 加入索引」）以及 Worktree、Blame、Cherry-Pick 等中文术语。

### 变更（品牌升级）

- 项目更名为 **Lightweight Git（轻量 Git）**（原名 Rebased Lite），同步更新应用标题、界面文案、品牌图标、可执行文件名、安装包标识、CI 产物名与发布脚本；旧版橙色的 Rebased 品牌标识替换为项目自有的蓝绿提交图图标。
- 应用标识改为 `io.github.xiaoyuan0459.lightweight-git`，应用数据目录随之变化，原 Rebased Lite 的本地数据（草稿、搁置、操作历史等）不会自动迁移。
- 环境变量更名为 `LIGHTWEIGHT_GIT_DATA_DIR`、`LIGHTWEIGHT_GIT_SEED_REPOS_FILE`、`LIGHTWEIGHT_GIT_BENCH_VISIT_ALL`，诊断日志文件名改为 `Lightweight-Git-diagnostics-*.txt`。
- `README.md` 重写为中文主文档并新增英文版 `README.en.md`，明确说明界面布局与工作流参考了 [Rebased](https://github.com/xiaoyuan0459/Rebased) 项目；更新贡献指南、安全策略与历史基线文档说明。

## [0.2.0] - 2026-12-21

### 修复

- 拒绝过期的冲突解决结果并保留外部已暂存的文件；仅在冲突一侧确认缺失时允许删除。
- 推送认证后要求重新确认预览；保留批量操作结果，结果未知的条目不进入重试。
- 批量提交显示完整路径集合；重置显示总数并分页加载历史；推送显示待推送提交数。
- 切换仓库时恢复选择、父提交与日期筛选；忽略迟到的 Diff 响应，并支持提交哈希搜索。
- 防止已清除的仓库会话在窗口重新聚焦时恢复；恢复真实 Git IPC 测试默认的 Node 入口。

### 新增

- Windows 安装向导支持本地化的目录选择；发布打包校验 NSIS 目录页与 MSI 文件夹选择控件。
- 问题反馈对话框可打开项目仓库或预填缺陷表单；可选的应用内跟踪记录最长覆盖 3 分钟，本地历史不再保存自由文本摘要。
- 支持浏览和创建 GitHub Pull Request（包括带 upstream 远端的 fork，以及将 fork 与 upstream 同步）和同项目 GitLab.com Merge Request（包括草稿）；可在客户端内分页浏览评审并查看描述。
- 在设置中管理 Git 账号档案与仓库凭据：按仓库绑定或切换账号、测试远端认证、开关 HTTP 路径使用、清除系统凭据。
- 界面支持简体中文与英文切换，并提供应用内操作结果通知。

## [0.1.0] - 2026-12-18

首个公开独立版本（Tauri 2 + Vue 3 + TypeScript + Rust），发布时项目名为 Rebased Lite。

### 主要特性

- **三栏 Git 工作区**：虚拟化 Canvas 提交图（前端会话最多保留 `4,000` 个提交、搜索 / 分支 / 作者筛选、多标签日志视图、合并父提交切换）、提交文件浏览，以及支持代码块与逐行选择的双栏 / 单栏差异视图。
- **双提交引擎与写入安全**：
  - 勾选模式使用隔离的临时 `GIT_INDEX_FILE`，并与显式 Git 暂存区模式并存。
  - 暂存、提交、储藏、搁置与还原全程使用字面量 pathspec（`GIT_LITERAL_PATHSPECS=1`），安全隔离 `a[12].txt` 这类文件名。
  - 指纹校验覆盖 HEAD OID、符号分支引用、暂存区 SHA-256 与内容 / 工作树哈希（`stateFingerprint`），拦截过期提交、重置、推送（`--force-with-lease`）、交互式变基与批量检出。
  - SQLite 持久化恢复记录（`PendingCommit`、`CommittedPendingIndexSync`、`HookRewroteTree`、`ExternalIndexChanged`），并单独处理 `commit_done_push_failed` 重试。
- **多仓库操作**：
  - 20 仓库总览区分活动仓库与 SQLite 缓存快照，最多额外关注 2 个实时监视器（可替换选择），支持按分支隔离的草稿、搁置（分层索引 + 工作树补丁）、储藏与变更列表。
  - 逐仓预检的批量获取、批量检出（带快照校验）、批量提交（附变更文件预览列表）与批量推送。
- **协作与进阶 Git**：
  - 合并、变基、交互式变基（`pick` / `reword` / `squash` / `fixup` / `drop` + 排序）、拣选、还原、三方冲突编辑器、标签管理、文件历史、代码块历史、逐行追溯（Blame），以及版本比较 / 树浏览。
  - 工作树（添加、锁定 / 解锁、清理、移除）、子模块、浅克隆补全、稀疏检出、`.git/info/exclude`、GPG 配置与 Git LFS（`ls-files`、`fetch`、`pull`、`prune` 与不可信保护）。

### 界面与工具

- 刷新桌面界面：自定义窗口边框、主题感知背景、Reka UI 基础组件、本地字体、语法高亮与紧凑文件树。
- 前端单元测试覆盖存储集成（`tests/appStore.test.ts`）与工具函数（`tests/utils.test.ts`）共 15 个 Node 测试场景。

### 发布基础设施与社区

- GitHub Actions CI（`ci.yml`）在 Windows、macOS 与 Ubuntu 上执行前端类型检查、测试与构建，Rust `fmt` / `clippy` / 工作区测试，以及 Tauri 发布构建，并缓存 pnpm 与 Rust 构建产物。
- 标签驱动的发布工作流（`release.yml`）构建 Windows（NSIS / MSI）、macOS arm64 + x64（DMG）与 Linux（DEB / RPM / AppImage）安装包，生成带版本号的便携二进制，校验标签与 `package.json`、`Cargo.toml`、`tauri.conf.json` 一致，并发布包含本更新日志的 GitHub Release。
- 开源项目配套：Issue / PR 模板、贡献指南、安全策略、行为准则、CODEOWNERS，以及内置 Inter 与 JetBrains Mono 字体的许可证文件。

### 验证与验收摘要（`0.1.0`）

- **Rust 与 IPC 端到端（`cargo test --workspace`）**：
  - `git-core`：2 个单元测试 + 24 个集成测试（`collaboration`、`commit_experiments`、`deep_ops`、`invariants_and_bench`、`optional_ops`、`read_path`）+ 默认忽略的 `bench_hot_paths` 全部通过。
  - `storage`：5 个单元 / 迁移测试通过。
  - `workspace`：10 个单元 / 并发测试（含 20 仓库 × 100 次切换压力测试）通过。
  - Tauri IPC 端到端（`tests/desktop.e2e.mjs`）：23/23 个真实 Git IPC 场景通过。
- **前端（`pnpm typecheck && pnpm test && pnpm build`）**：`vue-tsc --noEmit`、15/15 个 Node 测试（`tests/appStore.test.ts` + `tests/utils.test.ts`）与 `vite build` 全部通过。
- **Windows 20 仓库完整内存基线**（Windows 10.0.26300 x64、WebView2 `158.0.4370.61`、50,000 提交的活跃仓库聚焦 + 19 个 1,000 提交快照、静置 60 秒 + 1 Hz 采样 120 秒 × 5 轮）：
  - 5 轮全部通过（`overallPass = true`），私有工作集 P95：**99.62–119.53 MiB**（目标 ≤ 200 MiB）。
- **Windows 发布产物（发布时名称）**：
  - `rebased-lite.exe`（`12,252,672` 字节）
  - `Rebased Lite_0.1.0_x64-setup.exe`（`3,025,808` 字节，NSIS 安装包）
  - `Rebased Lite_0.1.0_x64_en-US.msi`（`4,284,416` 字节，MSI 安装包）
