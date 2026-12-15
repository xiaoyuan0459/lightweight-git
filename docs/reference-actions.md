# Rebased 操作对照表

[方案首页](README.md) · [界面与流程](interaction.md) · [开发与验收](engineering.md)

按工作流验收。一个工作流可以涉及多个操作，同一操作也可能出现在几个菜单中。
本表用于回查源码、发现遗漏和规划测试。它不代表已实现功能数量，也不证明这些入口都在发布版启用。

**取样范围**　2026-12-14 对照 [xiaoyuan0459/Rebased 的 ce76b45f](https://github.com/xiaoyuan0459/Rebased/tree/ce76b45f93425c39f2a211f1174e6679c9ece0aa)。
下列 9 个 XML 文件的本地 Git 对象哈希与该版本相同。用 XML 解析器读取各文件的 `action` 元素。
只统计定义。忽略注释、`reference`、组、动态生成的菜单及其他插件。
无 ID 时用 `@` 和实现类的短名定位。点击操作名可回到声明行。

| 声明来源 | 有 ID | 无 ID | 其中标为内部 |
| --- | ---: | ---: | ---: |
| [Git 后端](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml) | 113 | 12 | 8 |
| [Git 工具栏](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/frontend/resources/intellij.vcs.git.frontend.xml) | 1 | 0 | 0 |
| [Git 公共操作](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/shared/resources/intellij.vcs.git.shared.xml) | 8 | 1 | 0 |
| [版本控制](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml) | 108 | 0 | 2 |
| [提交图](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml) | 35 | 0 | 4 |
| [Diff 导航](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.xml) | 5 | 0 | 0 |
| [Diff 比较](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml) | 24 | 0 | 1 |
| [分布式版本控制](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/dvcs-impl/resources/intellij.platform.vcs.dvcs.impl.xml) | 6 | 0 | 0 |
| [按仓库分组](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/dvcs-impl/shared/resources/intellij.platform.vcs.dvcs.impl.shared.xml) | 1 | 0 | 0 |
| **合计** | **301** | **13** | **15** |

前三个 Git 清单共 122 个有 ID 的操作，另有 13 个无 ID 的操作。其余六个清单补足通用平台操作。
例如，推送、Cherry-pick、Shelf 和逐行勾选都需要检查平台声明。

## 如何使用

- 初步分配共 314 条。首版 120 条，0.2 91 条，0.3 49 条，后续 18 条，暂缓 21 条，排除 15 条。每条只列一次。
- 版本表示实现相关工作流的目标。相似入口可合并。平台动作名只提供线索，需在实机核对前置条件和效果。
- 例如首版支持整块选择。精确到单行的操作归入 0.2。强推只考虑带明确租约的保护模式。
- 仓库快速切换、快照、批量预检和内存上限是新需求。它们单独按[验收方案](engineering.md)验证。
- 后续实施时，为每组记录三端用例、构建号、复现步骤和结果。未拿到这些证据前保留“待验证”。

| 工作流 | 目标 | 验收重点 |
| --- | --- | --- |
| [R1 仓库与分支](#r1) | 首版 | 脏工作区切换遇到覆盖风险时停止。返回原仓库后还原视图。 |
| [R2 历史与定位](#r2) | 首版 | 跨页滚动后线条连续。选合并节点可切换父提交，右栏按选择更新。 |
| [R3 本地变更与 Diff](#r3) | 首版 | 区分工作区和历史 Diff。返回时焦点及滚动位置不丢。 |
| [R4 勾选提交](#r4) | 首版 | 只提交预览范围。推送取消时保留刚创建的提交。 |
| [R5 暂存区提交](#r5) | 首版 | 同一文件能同时出现在两组。切换模式不写入索引。 |
| [R6 远端操作](#r6) | 首版 | 非快进时停下。按仓库呈现获取结果。推送前显示远端和引用。 |
| [R7 合并与冲突](#r7) | 0.2 | 重启后由 Git 状态重建操作。显示双方来源和结果，逐文件确认。 |
| [R8 储藏与搁置](#r8) | 0.2 | 应用失败时保留原补丁。切换仓库不串用搁置记录。 |
| [R9 分支与多仓写入](#r9) | 0.2 | 先逐仓预检。部分成功可见。只重试失败项，重新确认目标。 |
| [R10 追溯与撤销](#r10) | 0.2 | 逐行选择包含相邻修改时验证最终补丁。恢复前可检查被覆盖内容。 |
| [R11 改写历史](#r11) | 0.3 | 展示改写清单和影响范围。远端引用改变时停止强推。 |
| [R12 工作树与特殊仓库](#r12) | 0.3 | 工作树分别记住草稿。共享引用串行写入。移除脏工作树前阻止误删。 |
| [R13 增强评审](#r13) | 0.3 | 切换布局和预览位置后，选中项与搜索条件保留。 |
| [R14 可选能力](#r14) | 后续 | 先核实日常价值。按需加载并复测内存。 |
| [R15 平台专属](#r15) | 暂缓 | 仅记录参考。需要新用户场景后再立项。 |
| [R16 内部标记](#r16) | 排除 | 不按对外功能计数。必要的外部操作单独验收。 |

## R1

**仓库与分支 · 首版 · 26 条**

打开、克隆、初始化、建分支、切换、搜索、分组和复制分支名。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.Init`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L88) | Git 后端 · 88 |
| [`Git.CreateNewBranch`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L106) | Git 后端 · 106 |
| [`Git.New.Branch.In.Log`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L131) | Git 后端 · 131 |
| [`Git.Branches`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L227) | Git 后端 · 227 |
| [`Git.Clone`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L245) | Git 后端 · 245 |
| [`@GitCheckoutFromInputAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L309) | Git 后端 · 309 |
| [`@GitCheckoutAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L313) | Git 后端 · 313 |
| [`@GitCheckoutAsNewBranch`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L315) | Git 后端 · 315 |
| [`Git.Rename.Local.Branch`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L341) | Git 后端 · 341 |
| [`Git.ShowBranches`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L376) | Git 后端 · 376 |
| [`Git.Toolbar.ShowMoreActions`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L381) | Git 后端 · 381 |
| [`Git.CreateNewBranch.FromCommit`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L427) | Git 后端 · 427 |
| [`main.toolbar.git.Branches`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/frontend/resources/intellij.vcs.git.frontend.xml#L30) | Git 工具栏 · 30 |
| [`git.branches.popup.filter.by.action`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/shared/resources/intellij.vcs.git.shared.xml#L46) | Git 公共操作 · 46 |
| [`git.branches.popup.filter.by.repository`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/shared/resources/intellij.vcs.git.shared.xml#L47) | Git 公共操作 · 47 |
| [`git.branches.group.by.directory`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/shared/resources/intellij.vcs.git.shared.xml#L49) | Git 公共操作 · 49 |
| [`git.branches.group.by.repository`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/shared/resources/intellij.vcs.git.shared.xml#L52) | Git 公共操作 · 52 |
| [`git.branches.show.recent`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/shared/resources/intellij.vcs.git.shared.xml#L55) | Git 公共操作 · 55 |
| [`git.branches.popup.resize`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/shared/resources/intellij.vcs.git.shared.xml#L57) | Git 公共操作 · 57 |
| [`Vcs.VcsClone`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L43) | 版本控制 · 43 |
| [`Vcs.Toolbar.ShowMoreActions`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L55) | 版本控制 · 55 |
| [`Start.Use.Vcs`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L93) | 版本控制 · 93 |
| [`Vcs.QuickListPopupAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L99) | 版本控制 · 99 |
| [`VcsToolbarLabelAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L415) | 版本控制 · 415 |
| [`Vcs.CopyCurrentBranchName`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/dvcs-impl/resources/intellij.platform.vcs.dvcs.impl.xml#L76) | 分布式版本控制 · 76 |
| [`ChangesView.GroupBy.Repository`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/dvcs-impl/shared/resources/intellij.platform.vcs.dvcs.impl.shared.xml#L23) | 按仓库分组 · 23 |

## R2

**历史与定位 · 首版 · 37 条**

提交图、搜索、引用、路径、导航、详情、父提交和双版本比较。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.Log`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L95) | Git 后端 · 95 |
| [`Git.Log.Branches.Change.Branch.Filter`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L132) | Git 后端 · 132 |
| [`Git.Log.Branches.Navigate.Log.To.Selected.Branch`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L138) | Git 后端 · 138 |
| [`Git.Log.Hide.Branches`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L142) | Git 后端 · 142 |
| [`Git.CompareWithBranch`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L172) | Git 后端 · 172 |
| [`Git.Ref.Compare.With`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L322) | Git 后端 · 322 |
| [`Git.Ref.Diff.With.Local`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L324) | Git 后端 · 324 |
| [`CopyPathFromRepositoryRootProvider`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L453) | Git 后端 · 453 |
| [`Show.Current.Revision`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L28) | 版本控制 · 28 |
| [`Compare.LastVersion`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L30) | 版本控制 · 30 |
| [`Compare.Selected`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L31) | 版本控制 · 31 |
| [`Compare.Specified`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L32) | 版本控制 · 32 |
| [`Vcs.OpenRepositoryVersion`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L288) | 版本控制 · 288 |
| [`CommittedChanges.Refresh`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L326) | 版本控制 · 326 |
| [`CommittedChanges.Filter`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L328) | 版本控制 · 328 |
| [`CommittedChanges.Details`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L330) | 版本控制 · 330 |
| [`VcsHistory.ShowAllAffected`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L372) | 版本控制 · 372 |
| [`Vcs.CopyRevisionNumberAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L497) | 版本控制 · 497 |
| [`Vcs.CopyCommitSubjectAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L500) | 版本控制 · 500 |
| [`Vcs.Log.GoToRef`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L184) | 提交图 · 184 |
| [`Vcs.Log.GoToParent`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L186) | 提交图 · 186 |
| [`Vcs.Log.GoToChild`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L189) | 提交图 · 189 |
| [`Vcs.Show.Log`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L192) | 提交图 · 192 |
| [`Vcs.Log.ShowTagNames`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L196) | 提交图 · 196 |
| [`Vcs.Log.ShowDetailsAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L201) | 提交图 · 201 |
| [`Vcs.Log.ShowDiffPreview`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L202) | 提交图 · 202 |
| [`Vcs.Log.ShowChangesFromParents`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L205) | 提交图 · 205 |
| [`Vcs.Log.ShowOnlyAffectedChanges`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L206) | 提交图 · 206 |
| [`Vcs.Log.ShowRootsColumnAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L207) | 提交图 · 207 |
| [`Vcs.Log.FocusTextFilter`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L209) | 提交图 · 209 |
| [`Vcs.Log.Refresh`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L221) | 提交图 · 221 |
| [`Vcs.Log.MatchCaseAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L227) | 提交图 · 227 |
| [`Vcs.Log.OpenRepositoryVersion`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L230) | 提交图 · 230 |
| [`Vcs.Log.ShowAllAffected`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L235) | 提交图 · 235 |
| [`Vcs.Log.CompareRevisions`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L237) | 提交图 · 237 |
| [`Vcs.Log.SelectInLog`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L245) | 提交图 · 245 |
| [`Vcs.Log.ShowSettingsAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L249) | 提交图 · 249 |

## R3

**本地变更与 Diff · 首版 · 23 条**

变更树、未跟踪文件、双栏与统一视图、跳转、外部编辑器、搜索。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.Add`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L166) | Git 后端 · 166 |
| [`CheckStatusForFiles`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L20) | 版本控制 · 20 |
| [`VcsShowNextChangeMarker`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L64) | 版本控制 · 64 |
| [`VcsShowPrevChangeMarker`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L66) | 版本控制 · 66 |
| [`VcsShowCurrentChangeMarker`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L71) | 版本控制 · 71 |
| [`ChangesView.Refresh`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L80) | 版本控制 · 80 |
| [`ChangesView.SingleClickPreview`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L86) | 版本控制 · 86 |
| [`ChangesView.EditSource`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L194) | 版本控制 · 194 |
| [`ChangesView.AddUnversioned`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L201) | 版本控制 · 201 |
| [`ChangesView.RemoveDeleted`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L205) | 版本控制 · 205 |
| [`Vcs.EditSource`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L286) | 版本控制 · 286 |
| [`ChangesView.Browse`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L376) | 版本控制 · 376 |
| [`Vcs.ShowDiffChangedLines`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L455) | 版本控制 · 455 |
| [`Vcs.Diff.ShowDiffInEditorTab`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L462) | 版本控制 · 462 |
| [`Vcs.Diff.ToggleSearchInChanges`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L489) | 版本控制 · 489 |
| [`Vcs.Show.Local.Changes`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L641) | 版本控制 · 641 |
| [`Diff.PrevChange`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.xml#L144) | Diff 导航 · 144 |
| [`Diff.NextChange`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.xml#L148) | Diff 导航 · 148 |
| [`PreviousDiff`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.xml#L152) | Diff 导航 · 152 |
| [`NextDiff`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.xml#L156) | Diff 导航 · 156 |
| [`Diff.OpenInEditor`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.xml#L160) | Diff 导航 · 160 |
| [`Diff.ShowDiff`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L3) | Diff 比较 · 3 |
| [`CloseDiffEditor`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L18) | Diff 比较 · 18 |

## R4

**勾选提交 · 首版 · 10 条**

勾选文件和完整代码块、提交说明、Amend、检查、提交并推送。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.Commit.And.Push.Executor`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L159) | Git 后端 · 159 |
| [`CheckinProject`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L10) | 版本控制 · 10 |
| [`ChangesView.ToggleCommitUi`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L14) | 版本控制 · 14 |
| [`CheckinFiles`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L18) | 版本控制 · 18 |
| [`Vcs.ShowMessageHistory`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L398) | 版本控制 · 398 |
| [`Vcs.ToggleAmendCommitMode`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L407) | 版本控制 · 407 |
| [`ChangesView.ShowCommitOptions`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L411) | 版本控制 · 411 |
| [`Vcs.RunCommitChecks`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L413) | 版本控制 · 413 |
| [`ActivateCommitToolWindow`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L625) | 版本控制 · 625 |
| [`Vcs.Commit.CloseDialog`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L693) | 版本控制 · 693 |

## R5

**暂存区提交 · 首版 · 14 条**

模式切换、暂存、取消暂存、整文件或代码块、分组及三份内容两两比较。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.Show.Stage`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L457) | Git 后端 · 457 |
| [`Git.Commit.Stage`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L458) | Git 后端 · 458 |
| [`Git.Stage.Enable`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L464) | Git 后端 · 464 |
| [`Git.Stage.Disable`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L465) | Git 后端 · 465 |
| [`Git.Stage.Add`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L466) | Git 后端 · 466 |
| [`Git.Stage.Reset`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L468) | Git 后端 · 468 |
| [`Git.Stage.ToggleIgnored`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L474) | Git 后端 · 474 |
| [`Git.Stage.Add.All`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L478) | Git 后端 · 478 |
| [`Git.Stage.Add.Tracked`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L479) | Git 后端 · 479 |
| [`Git.Stage.Show.Staged`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L480) | Git 后端 · 480 |
| [`Git.Stage.Show.Local`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L481) | Git 后端 · 481 |
| [`Git.Stage.Compare.Local.Staged`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L482) | Git 后端 · 482 |
| [`Git.Stage.Compare.Staged.Local`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L483) | Git 后端 · 483 |
| [`Git.Stage.Compare.Staged.Head`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L484) | Git 后端 · 484 |

## R6

**远端操作 · 首版 · 10 条**

拉取、获取、推送、上游、远端、基础签名及可见错误。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.Pull`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L214) | Git 后端 · 214 |
| [`Git.Fetch`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L215) | Git 后端 · 215 |
| [`Git.Configure.Remotes`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L244) | Git 后端 · 244 |
| [`@GitPushBranchAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L333) | Git 后端 · 333 |
| [`Git.Branches.Popup.Fetch`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L638) | Git 后端 · 638 |
| [`Vcs.UpdateProject`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L49) | 版本控制 · 49 |
| [`IncomingChanges.Refresh`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L365) | 版本控制 · 365 |
| [`Vcs.ShowConsoleTab`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L629) | 版本控制 · 629 |
| [`Vcs.Push`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/dvcs-impl/resources/intellij.platform.vcs.dvcs.impl.xml#L80) | 分布式版本控制 · 80 |
| [`Vcs.Push.Simple`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/dvcs-impl/resources/intellij.platform.vcs.dvcs.impl.xml#L89) | 分布式版本控制 · 89 |

## R7

**合并与冲突 · 0.2 · 30 条**

合并、变基、拣选、回退、三方冲突解决、继续、跳过或中止。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.Revert.In.Log`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L112) | Git 后端 · 112 |
| [`Git.Rebase.Abort`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L190) | Git 后端 · 190 |
| [`Git.Rebase.Continue`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L191) | Git 后端 · 191 |
| [`Git.Rebase.Skip`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L192) | Git 后端 · 192 |
| [`Git.Merge.Commit`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L196) | Git 后端 · 196 |
| [`Git.Merge.Abort`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L197) | Git 后端 · 197 |
| [`Git.Merge`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L218) | Git 后端 · 218 |
| [`Git.Rebase`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L220) | Git 后端 · 220 |
| [`Git.ResolveConflicts`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L222) | Git 后端 · 222 |
| [`Git.RevertResolved`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L223) | Git 后端 · 223 |
| [`Git.Revert.Abort`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L249) | Git 后端 · 249 |
| [`Git.CherryPick.Continue`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L250) | Git 后端 · 250 |
| [`Git.CherryPick.Abort`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L251) | Git 后端 · 251 |
| [`@GitCheckoutWithRebaseAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L316) | Git 后端 · 316 |
| [`@GitRebaseBranchAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L327) | Git 后端 · 327 |
| [`@GitMergeRefAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L328) | Git 后端 · 328 |
| [`@GitPullBranchAction$WithRebase`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L336) | Git 后端 · 336 |
| [`@GitPullBranchAction$WithMerge`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L337) | Git 后端 · 337 |
| [`Git.Stage.AcceptTheirs`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L470) | Git 后端 · 470 |
| [`Git.Stage.AcceptYours`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L471) | Git 后端 · 471 |
| [`Git.Stage.Merge`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L472) | Git 后端 · 472 |
| [`Git.Stage.ThreeSideDiff`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L473) | Git 后端 · 473 |
| [`Git.ChangesView.Merge`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L489) | Git 后端 · 489 |
| [`Git.ChangesView.AcceptTheirs`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L490) | Git 后端 · 490 |
| [`Git.ChangesView.AcceptYours`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L491) | Git 后端 · 491 |
| [`main.toolbar.git.MergeRebase`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L605) | Git 后端 · 605 |
| [`Git.Checkout.Update`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/shared/resources/intellij.vcs.git.shared.xml#L62) | Git 公共操作 · 62 |
| [`Vcs.IntegrateProject`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L104) | 版本控制 · 104 |
| [`CommittedChanges.Revert`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L333) | 版本控制 · 333 |
| [`Vcs.CherryPick`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/dvcs-impl/resources/intellij.platform.vcs.dvcs.impl.xml#L79) | 分布式版本控制 · 79 |

## R8

**储藏与搁置 · 0.2 · 33 条**

Git Stash 与应用 Shelf、变更列表、补丁、选择文件、冲突后保留源。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.Stash`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L203) | Git 后端 · 203 |
| [`Git.Unstash`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L204) | Git 后端 · 204 |
| [`Git.Stage.Stash.Files`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L486) | Git 后端 · 486 |
| [`Git.Stash.Pop`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L554) | Git 后端 · 554 |
| [`Git.Stash.Apply`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L555) | Git 后端 · 555 |
| [`Git.Stash.UnstashAs`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L556) | Git 后端 · 556 |
| [`Git.Stash.Drop`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L557) | Git 后端 · 557 |
| [`Git.Show.Stash`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L559) | Git 后端 · 559 |
| [`Git.Stash.Refresh`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L563) | Git 后端 · 563 |
| [`Git.Stash.Toggle.Split.Preview`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L564) | Git 后端 · 564 |
| [`ChangesView.CreatePatch`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L109) | 版本控制 · 109 |
| [`ChangesView.ApplyPatch`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L111) | 版本控制 · 111 |
| [`ChangesView.ApplyPatchFromClipboard`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L112) | 版本控制 · 112 |
| [`ChangesView.Shelve`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L113) | 版本控制 · 113 |
| [`ChangesView.NewChangeList`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L150) | 版本控制 · 150 |
| [`ChangesView.Rename`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L152) | 版本控制 · 152 |
| [`ChangesView.RemoveChangeList`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L154) | 版本控制 · 154 |
| [`ChangesView.SetDefault`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L156) | 版本控制 · 156 |
| [`ChangesView.Move`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L158) | 版本控制 · 158 |
| [`ChangesView.SaveToShelve`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L167) | 版本控制 · 167 |
| [`ChangesView.CreatePatchToClipboard`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L214) | 版本控制 · 214 |
| [`ShelveChanges.UnshelveWithDialog`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L235) | 版本控制 · 235 |
| [`ShelvedChanges.Restore`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L237) | 版本控制 · 237 |
| [`ChangesView.CreatePatchFromChanges`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L241) | 版本控制 · 241 |
| [`ShelvedChanges.ImportPatches`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L244) | 版本控制 · 244 |
| [`ShelvedChanges.Rename`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L246) | 版本控制 · 246 |
| [`ShelvedChanges.ShowHideDeleted`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L260) | 版本控制 · 260 |
| [`Vcs.Shelf.Apply`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L266) | 版本控制 · 266 |
| [`Vcs.Shelf.Pop`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L267) | 版本控制 · 267 |
| [`Vcs.Shelf.Drop`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L268) | 版本控制 · 268 |
| [`Vcs.Shelf.UnshelveChanges`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L269) | 版本控制 · 269 |
| [`Vcs.Shelf.UnshelveChangesAndRemove`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L270) | 版本控制 · 270 |
| [`Vcs.Show.Shelf`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L642) | 版本控制 · 642 |

## R9

**分支与多仓写入 · 0.2 · 8 条**

标签、删除、切换并更新、联动分支选择和批量操作。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.CheckoutRevision`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L105) | Git 后端 · 105 |
| [`Git.CreateNewTag`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L109) | Git 后端 · 109 |
| [`Git.Tag`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L233) | Git 后端 · 233 |
| [`@GitUpdateSelectedBranchAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L332) | Git 后端 · 332 |
| [`@GitDeleteRefAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L343) | Git 后端 · 343 |
| [`Git.Tag.Push`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L348) | Git 后端 · 348 |
| [`git.branches.show.tags`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/shared/resources/intellij.vcs.git.shared.xml#L37) | Git 公共操作 · 37 |
| [`@GitBranchesTreePopupTrackReposSynchronouslyAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/shared/resources/intellij.vcs.git.shared.xml#L54) | Git 公共操作 · 54 |

## R10

**追溯与撤销 · 0.2 · 20 条**

文件历史、Blame、恢复、选区回滚、逐行选择、三版本并列。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.Stage.Revert`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L469) | Git 后端 · 469 |
| [`Git.Stage.Compare.Three.Versions`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L485) | Git 后端 · 485 |
| [`Vcs.ShowTabbedFileHistory`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L4) | 版本控制 · 4 |
| [`Vcs.ShowHistoryForRevision`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L7) | 版本控制 · 7 |
| [`Annotate`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L22) | 版本控制 · 22 |
| [`Vcs.GetVersion`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L38) | 版本控制 · 38 |
| [`Vcs.RefreshFileHistory`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L39) | 版本控制 · 39 |
| [`Vcs.ShowDiffWithLocal.Before`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L41) | 版本控制 · 41 |
| [`Vcs.ShowDiffWithLocal`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L42) | 版本控制 · 42 |
| [`ChangesView.Revert`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L136) | 版本控制 · 136 |
| [`ChangesView.RevertFiles`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L138) | 版本控制 · 138 |
| [`Vcs.RevertSelectedChanges`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L289) | 版本控制 · 289 |
| [`Vcs.ApplySelectedChanges`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L291) | 版本控制 · 291 |
| [`FileHistory.AnnotateRevision`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L310) | 版本控制 · 310 |
| [`Vcs.Diff.IncludeChangedLinesIntoCommit`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L447) | 版本控制 · 447 |
| [`Vcs.Diff.ExcludeChangedLinesFromCommit`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L448) | 版本控制 · 448 |
| [`Vcs.Diff.IncludeWholeChangedLinesIntoCommit`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L449) | 版本控制 · 449 |
| [`Vcs.RollbackChangedLines`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L454) | 版本控制 · 454 |
| [`Vcs.Operations.Popup.Annotate`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L650) | 版本控制 · 650 |
| [`Vcs.Log.AnnotateRevisionAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L232) | 提交图 · 232 |

## R11

**改写历史 · 0.3 · 14 条**

重置、撤销提交、交互式变基、压缩、整理提交、挑出修改、安全强推。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.PushUpToCommit`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L110) | Git 后端 · 110 |
| [`Git.Reset.In.Log`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L111) | Git 后端 · 111 |
| [`Git.Uncommit`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L113) | Git 后端 · 113 |
| [`Git.Reword.Commit`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L114) | Git 后端 · 114 |
| [`Git.Squash.Commits`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L115) | Git 后端 · 115 |
| [`Git.Drop.Commits`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L116) | Git 后端 · 116 |
| [`Git.Drop.Selected.Changes`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L123) | Git 后端 · 123 |
| [`Git.InMemory.Extract.Selected.Changes`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L127) | Git 后端 · 127 |
| [`Git.Fixup.To.Commit`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L156) | Git 后端 · 156 |
| [`Git.Squash.Into.Commit`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L157) | Git 后端 · 157 |
| [`Git.Interactive.Rebase`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L158) | Git 后端 · 158 |
| [`Git.Reset`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L234) | Git 后端 · 234 |
| [`Git.Log.HighlightCherryPickedCommits`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L436) | Git 后端 · 436 |
| [`Vcs.Push.Force`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/dvcs-impl/resources/intellij.platform.vcs.dvcs.impl.xml#L90) | 分布式版本控制 · 90 |

## R12

**工作树与特殊仓库 · 0.3 · 10 条**

多工作树管理、浅仓库、排除规则、稀疏检出等。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.Show.WorkingTrees`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L117) | Git 后端 · 117 |
| [`Git.CreateNewWorkingTree`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L121) | Git 后端 · 121 |
| [`Git.Unshallow`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L216) | Git 后端 · 216 |
| [`@GitOpenExistingWorkingTreeForLocalBranchAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L314) | Git 后端 · 314 |
| [`Git.OpenExcludeFile`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L445) | Git 后端 · 445 |
| [`Git.WorkingTrees.Remove`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L641) | Git 后端 · 641 |
| [`Git.WorkingTrees.Open`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L643) | Git 后端 · 643 |
| [`Git.WorkingTrees.Refresh`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L647) | Git 后端 · 647 |
| [`Git.WorkingTrees.Prune`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L649) | Git 后端 · 649 |
| [`Git.WorkingTrees.ToggleLock`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L651) | Git 后端 · 651 |

## R13

**增强评审 · 0.3 · 25 条**

浏览历史目录、选区历史、分支联动、布局偏好、合并 Diff、正则与紧凑标签。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.BrowseRepoAtRevision`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L101) | Git 后端 · 101 |
| [`Git.Log.Branches.Change.Branch.Filter.On.Selection`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L147) | Git 后端 · 147 |
| [`Git.Log.Branches.Navigate.Log.To.Branch.On.Selection`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L149) | Git 后端 · 149 |
| [`Vcs.ShowHistoryForBlock`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L34) | 版本控制 · 34 |
| [`Vcs.CombinedDiff.CaretToPrevBlock`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L173) | 版本控制 · 173 |
| [`Vcs.CombinedDiff.CaretToNextBlock`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L178) | 版本控制 · 178 |
| [`Vcs.CombinedDiff.ToggleCollapseBlock`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L183) | 版本控制 · 183 |
| [`Vcs.MoveChangedLinesToChangelist`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L456) | 版本控制 · 456 |
| [`Vcs.Diff.ToggleDiffAligningMode`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L458) | 版本控制 · 458 |
| [`Vcs.Diff.EnableDisableCombinedDiff`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L473) | 版本控制 · 473 |
| [`Vcs.CombinedDiff.ToggleCollapseAllBlock`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L479) | 版本控制 · 479 |
| [`Vcs.Log.CompactReferencesView`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L195) | 提交图 · 195 |
| [`Vcs.Log.AlignLabels`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L197) | 提交图 · 197 |
| [`Vcs.Log.CollapseAll`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L198) | 提交图 · 198 |
| [`Vcs.Log.ExpandAll`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L199) | 提交图 · 199 |
| [`Vcs.Log.ShowLongEdges`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L200) | 提交图 · 200 |
| [`Vcs.Log.MoveDiffPreviewToBottom`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L203) | 提交图 · 203 |
| [`Vcs.Log.MoveDiffPreviewToRight`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L204) | 提交图 · 204 |
| [`Vcs.Log.PreferCommitDate`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L208) | 提交图 · 208 |
| [`Vcs.Log.OpenAnotherTabInEditor`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L217) | 提交图 · 217 |
| [`Vcs.Log.ShowTooltip`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L222) | 提交图 · 222 |
| [`Vcs.Log.EnableFilterByRegexAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L224) | 提交图 · 224 |
| [`CompareTwoFiles`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L6) | Diff 比较 · 6 |
| [`SwapSidesInDiffWindow`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L44) | Diff 比较 · 44 |
| [`SwapThreeWayColorModeInDiffWindow`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L46) | Diff 比较 · 46 |

## R14

**可选能力 · 后续 · 18 条**

集成评审、单独窗口、附加暂存与储藏选项、空白比较、签名设置。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.Stage.Add.No.Content`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L467) | Git 后端 · 467 |
| [`Git.Stage.ToggleCommitAll`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L475) | Git 后端 · 475 |
| [`Git.Stash.Silently`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L497) | Git 后端 · 497 |
| [`Git.Stash.Clear`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L558) | Git 后端 · 558 |
| [`gpg.agent.configuration`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L636) | Git 后端 · 636 |
| [`Git.WorkingTrees.OpenReview`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L652) | Git 后端 · 652 |
| [`ChangesView.ShelveSilently`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L160) | 版本控制 · 160 |
| [`ChangesView.UnshelveSilently`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L252) | 版本控制 · 252 |
| [`Vcs.ReformatCommitMessage`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L395) | 版本控制 · 395 |
| [`Vcs.Diff.ShowDiffInNewWindow`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L466) | 版本控制 · 466 |
| [`CommitView.CloseWindowedFloatingTwOnCommit`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L631) | 版本控制 · 631 |
| [`Diff.ShowStandaloneDiff`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L5) | Diff 比较 · 5 |
| [`CompareFileWithEditor`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L11) | Diff 比较 · 11 |
| [`CompareClipboardWithSelection`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L12) | Diff 比较 · 12 |
| [`ShowBlankDiffWindow`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L14) | Diff 比较 · 14 |
| [`OpenBlankEditorInBlankDiffWindow`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L41) | Diff 比较 · 41 |
| [`OpenFileEditorInBlankDiffWindow`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L42) | Diff 比较 · 42 |
| [`ToggleThreeSideInBlankDiffWindow`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L45) | Diff 比较 · 45 |

## R15

**平台专属 · 暂缓 · 21 条**

非 Git 操作、IDE 分析、独立目录同步、通用索引与内部工具。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`UpdateFiles`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L19) | 版本控制 · 19 |
| [`IntegrateFiles`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L21) | 版本控制 · 21 |
| [`Compare.SameVersion`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L29) | 版本控制 · 29 |
| [`ChangesView.Edit`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L207) | 版本控制 · 207 |
| [`CommittedChanges.Clear`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L335) | 版本控制 · 335 |
| [`CloseAllUnmodifiedEditors`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L441) | 版本控制 · 441 |
| [`Vcs.Diff.ResolveConflictsInImports`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L461) | 版本控制 · 461 |
| [`AnnotateStackTraceAction.show.files.modification.info`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L645) | 版本控制 · 645 |
| [`Vcs.Log.ResumeIndexing`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L239) | 提交图 · 239 |
| [`DirDiffMenu.SetCopyToRight`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L22) | Diff 比较 · 22 |
| [`DirDiffMenu.SetCopyToLeft`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L24) | Diff 比较 · 24 |
| [`DirDiffMenu.SetDelete`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L26) | Diff 比较 · 26 |
| [`DirDiffMenu.SetNoOperation`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L28) | Diff 比较 · 28 |
| [`DirDiffMenu.MirrorToRight`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L29) | Diff 比较 · 29 |
| [`DirDiffMenu.MirrorToLeft`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L31) | Diff 比较 · 31 |
| [`DirDiffMenu.Exclude`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L33) | Diff 比较 · 33 |
| [`DirDiffMenu.SetDefault`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L34) | Diff 比较 · 34 |
| [`DirDiffMenu.WarnOnDeletion`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L35) | Diff 比较 · 35 |
| [`DirDiffMenu.CompareNewFilesWithEachOtherAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L36) | Diff 比较 · 36 |
| [`DirDiffMenu.CancelComparingNewFilesWithEachOther`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L38) | Diff 比较 · 38 |
| [`CheckIgnoredAndNotExcludedDirectories`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/dvcs-impl/resources/intellij.platform.vcs.dvcs.impl.xml#L117) | 分布式版本控制 · 117 |

## R16

**内部标记 · 排除 · 15 条**

原清单有 internal 标记的动作。

| 操作标识或实现类 | 来源 |
| --- | --- |
| [`Git.Cleanup.Branches`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L178) | Git 后端 · 178 |
| [`git.update.force.pushed.branch`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L282) | Git 后端 · 282 |
| [`Git.FindMergedLocalBranches`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L284) | Git 后端 · 284 |
| [`Git.PrefillRecentPushTargets`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L286) | Git 后端 · 286 |
| [`Git.Log.Show.Command`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L385) | Git 后端 · 385 |
| [`Git.AddCommitToRemoteBranch`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L419) | Git 后端 · 419 |
| [`Git.PushSelectedCommits`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L422) | Git 后端 · 422 |
| [`git4idea.commands.TestGitHttpLoginDialogAction`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml#L452) | Git 后端 · 452 |
| [`Vcs.Diff.ShowCombinedDiff`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L169) | 版本控制 · 169 |
| [`MarkFileDirty`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-impl/resources/META-INF/VcsActions.xml#L678) | 版本控制 · 678 |
| [`Vcs.Log.InvalidateCaches`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L241) | 提交图 · 241 |
| [`Vcs.Log.CheckSelectedCommitsIndexData`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L242) | 提交图 · 242 |
| [`Vcs.Log.CheckFirstCommitsIndexData`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L243) | 提交图 · 243 |
| [`Vcs.Log.ShowBigRepositories`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/vcs-log/impl/resources/intellij.platform.vcs.log.impl.xml#L244) | 提交图 · 244 |
| [`Diff.OpenDiffInEditor`](https://github.com/xiaoyuan0459/Rebased/blob/ce76b45f93425c39f2a211f1174e6679c9ece0aa/platform/diff-impl/resources/intellij.platform.diff.impl.actions.xml#L21) | Diff 比较 · 21 |
