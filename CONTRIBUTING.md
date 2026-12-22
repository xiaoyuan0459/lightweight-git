# 贡献指南

感谢你考虑参与 Lightweight Git（轻量 Git）。本项目是一个独立的轻量级 Git 桌面客户端，界面与工作流参考了 [Rebased](https://github.com/xiaoyuan0459/Rebased)，任何 bug 报告、文档修正和功能改进都有帮助。

## 环境准备

- 系统 Git 2.30+，并可在 `PATH` 中直接调用
- Node.js 22 与 pnpm 11：`corepack enable && corepack prepare pnpm@11.0.9 --activate`
- Rust 稳定版工具链，包含 `rustfmt` 与 `clippy`
- 对应平台的 WebView / Tauri 依赖：Windows WebView2、macOS Xcode Command Line Tools、Linux `libwebkit2gtk-4.1-dev` 等（可参照 [CI 配置](.github/workflows/ci.yml)）
- Git LFS（仅 LFS 相关功能与测试需要）

## 本地开发与验证

```sh
pnpm install --frozen-lockfile
pnpm tauri dev
```

提交前请运行与 CI 相同的检查：

```sh
pnpm typecheck
pnpm test
pnpm build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`cargo test --workspace` 包含基于临时 Git 仓库的桌面 IPC 端到端测试，运行前需要 Node.js 与已安装的前端依赖。Node 直接导入客户端 API，这条导入链中的相对路径需包含 `.ts` 扩展名。IPC 测试替换了 WebView 传输层，界面交互仍需单独验收。

涉及多仓库内存表现时，可另外运行 [20 仓内存基准](docs/m0-windows-baseline.md)：

```sh
node scripts/generate-fixture.mjs --profile full --out .bench-fixture
node scripts/measure-memory.mjs --bin target/release/lightweight-git.exe --mode 20-repos --repos-file .bench-fixture/repos.txt --visit-all --settle 60 --duration 120 --rounds 5 --out .bench-output
```

## 提交与 Pull Request

1. Fork 仓库，从 `main` 创建独立分支，例如 `fix/commit-fingerprint`。
2. 一个 PR 只处理一件事；提交信息使用 `feat:`、`fix:`、`docs:`、`refactor:`、`test:`、`chore:` 等前缀。
3. 描述变更动机、用户可见影响和验证方式；关联对应 Issue（如 `Closes #123`）。
4. 涉及行为变化时，同步更新 README、docs/ 或 CHANGELOG，并补充测试。
5. 确保所有检查通过后再发起 PR；CI 会在 Windows、macOS、Linux 三端执行。

不要向仓库提交凭据、个人仓库路径或生成物（`node_modules/`、`target/`、`dist/`、`.bench-fixture/` 等已被忽略）。

## 报告问题与安全漏洞

- 功能缺陷、体验问题与需求建议请使用 [Issue 模板](https://github.com/xiaoyuan0459/lightweight-git/issues/new/choose)。
- 安全相关问题不要公开 Issue，请按 [SECURITY.md](SECURITY.md) 的私密渠道报告。

## 代码规范

- Rust：`cargo fmt` + `cargo clippy -D warnings`；提交路径继续使用系统 Git 进程，避免引入第二套 Git 实现。
- TypeScript / Vue：`vue-tsc` 类型检查通过；新增组件优先复用 `src/components/ui/` 与现有样式 token。
- 提交安全相关改动时，请说明对临时索引、指纹校验、工作树隔离和写入锁的影响。

## 发布

维护者推送 `v*` 标签后，[Release 工作流](.github/workflows/release.yml)会在三端构建安装包、校验标签与 `package.json` 版本一致，并发布到 GitHub Releases。
