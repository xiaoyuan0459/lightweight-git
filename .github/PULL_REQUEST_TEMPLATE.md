## 变更说明

<!-- 说明做了什么、为什么做，以及对用户可见的影响 -->

## 相关 Issue

<!-- 例如：Closes #123 -->

## 变更类型

- [ ] 缺陷修复
- [ ] 新功能
- [ ] 文档
- [ ] 重构 / 测试 / 构建与 CI

## 验证

- [ ] `pnpm typecheck && pnpm test && pnpm build`
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`（含桌面 IPC 端到端场景）
- [ ] 行为变化已同步到 README / docs / CHANGELOG
- [ ] 已补充或更新相应测试

## 风险与备注

<!-- 写入安全、跨仓库状态、提交指纹等敏感路径的改动，请说明验证方式 -->
