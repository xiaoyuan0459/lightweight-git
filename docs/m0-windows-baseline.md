# Windows M0 实机内存基线记录

[方案首页](README.md) · [开发与验收](engineering.md)

2026-12-14 · Windows 10.0.26300 x64 · Release 构建 (`rebased-lite.exe`) · 采样脚本 [`measure-memory.mjs`](../../lightweight-git/scripts/measure-memory.mjs)

## 1. 测试环境与采样口径

- 操作系统：`Windows_NT 10.0.26300 (win32/x64)`
- Git 版本：`git version 2.56.1.windows.1`
- WebView2 Runtime：`158.0.4370.61`
- 数据隔离：每轮使用独立临时目录 `REBASED_LITE_DATA_DIR`（含 WebView2 `--user-data-dir` 与 SQLite 状态库）
- 进程归属依据：主进程 PID 树 + `--user-data-dir` 命令行匹配，对 PID 去重后统计
- 主指标：`PrivateWorkingSetSize`（`PROCESS_MEMORY_COUNTERS_EX2`），同步记录原始 `WorkingSetSize` 之和
- 本次采用缩减采样窗口（静置 15 秒、采样 30 秒 1 Hz、2 轮）与 `quick` 夹具（1 活跃仓 500 提交/200 文件 + 19 冷仓 50 提交/64 文件，已启动预访问全 20 仓快照）

## 2. 实测汇总

| 场景 | 轮次 | 主指标中位数 (MiB) | 主指标 P95 (MiB) | 主指标最大值 (MiB) | 原始 WorkingSet P95 (MiB) | 进程数 | 对比 200 MiB 阈值 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| 空壳窗口 (`empty-shell`) | 1 | 80.42 | 80.45 | 80.45 | 394.57 | 7 | 通过 |
| 空壳窗口 (`empty-shell`) | 2 | 80.60 | 80.64 | 80.64 | 394.82 | 7 | 通过 |
| 20 仓已访问 (`20-repos`, `visitAll=true`) | 1 | 98.11 | 98.23 | 98.87 | 424.75 | 7 | 通过 |
| 20 仓已访问 (`20-repos`, `visitAll=true`) | 2 | 94.57 | 95.71 | 95.77 | 417.83 | 7 | 通过 |

20 仓模式相对空壳模式的私有工作集增量约为 **15.1–17.8 MiB**。整个过程没有常驻的 `git.exe` 子进程。

## 3. 进程角色拆分（20 仓第 2 轮末次采样）

| 进程 | 归属依据 | 私有工作集 (MiB) | WorkingSet (MiB) |
| --- | --- | ---: | ---: |
| `rebased-lite.exe`（Rust 主进程） | `main-pid` | 5.43 | 35.68 |
| `msedgewebview2.exe`（Browser 主控） | `webview-user-data-dir` | 25.20 | 121.04 |
| `msedgewebview2.exe`（Renderer 渲染） | `webview-user-data-dir` | 27.70 | 88.39 |
| `msedgewebview2.exe`（GPU 进程） | `webview-user-data-dir` | 24.31 | 80.07 |
| `msedgewebview2.exe`（Utility 1） | `webview-user-data-dir` | 6.66 | 45.53 |
| `msedgewebview2.exe`（Utility 2） | `webview-user-data-dir` | 2.77 | 24.12 |
| `msedgewebview2.exe`（Crashpad） | `webview-user-data-dir` | 2.17 | 23.00 |

## 4. 尚未完成的完整放行项

- 仍需使用 [`generate-fixture.mjs`](../../lightweight-git/scripts/generate-fixture.mjs) 的 `--profile full`（5 万提交/1 万文件活跃仓 + 19 个 1,000 提交仓）并在 60 秒静置、120 秒采样、5 轮条件下复测。（已于下方 `0.3.0` 完整基线中完成 Windows 复测。）
- 仍需在 macOS 与 Linux 实机运行对应构建与采样。

## 5. `0.3.0` Full Profile 完整放行实测（5 轮，2026-12-14）

- 目标程序：`rebased-lite.exe` `0.3.0`（Release 体积 `11.01 MiB` / `11,542,528` 字节，`opt-level = "s"` + `thin` LTO + strip）
- 夹具规模：`generate-fixture.mjs --profile full`（`repo-00-active` 含 50,000 提交 / 10,000 文件 / 50 个脏改动 + `repo-01..19` 各 1,000 提交 / 1,000 文件，含中文路径、重命名与二进制文件）
- 采样口径：`empty-shell`（静置 30 秒 / 采样 60 秒 / 2 轮，于终版重建前同代 0.3.0 Release 壳测得）与 `20-repos --visit-all`（静置 60 秒 / 采样 120 秒 1 Hz / 5 轮，终版 `11.01 MiB` 二进制实测，`GitLogSession` 已改为按页无驻留短命进程读取）

### 汇总表

| 场景 | 轮次 | 主指标中位数 (MiB) | 主指标 P95 (MiB) | 主指标最大值 (MiB) | 原始 WorkingSet P95 (MiB) | 峰值进程数 | 对比 200 MiB 阈值 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| 空壳窗口 (`empty-shell`) | 1 | 78.49 | 80.96 | 80.96 | 395.16 | 7 | 通过 |
| 空壳窗口 (`empty-shell`) | 2 | 79.13 | 82.56 | 82.56 | 398.97 | 7 | 通过 |
| 20 仓全访问 (`20-repos`, `--profile full`, `visitAll=true`) | 1 | 92.78 | 96.97 | 102.44 | 421.12 | 8 | 通过 |
| 20 仓全访问 (`20-repos`, `--profile full`, `visitAll=true`) | 2 | 91.91 | 96.72 | 100.94 | 426.49 | 8 | 通过 |
| 20 仓全访问 (`20-repos`, `--profile full`, `visitAll=true`) | 3 | 93.36 | 97.31 | 97.32 | 423.17 | 7 | 通过 |
| 20 仓全访问 (`20-repos`, `--profile full`, `visitAll=true`) | 4 | 94.73 | 99.62 | 99.64 | 423.74 | 7 | 通过 |
| 20 仓全访问 (`20-repos`, `--profile full`, `visitAll=true`) | 5 | 91.94 | 96.54 | 113.74 | 420.69 | 8 | 通过 |

全部 5 轮 `verified === true` 且 `passed200MiB === true`（`overallPass = true`）。20 仓全访问 5 轮 P95 范围为 **96.54–99.62 MiB**，对比 200 MiB 上限余量超过 100 MiB。

### 进程角色拆分（Full Profile 第 5 轮末次采样，共 7 进程）

| 进程 | 归属依据 | 私有工作集 (MiB) | WorkingSet (MiB) |
| --- | --- | ---: | ---: |
| `rebased-lite.exe`（Rust 主进程） | `main-pid` | 5.73 | 35.98 |
| `msedgewebview2.exe`（Browser 主控） | `webview-user-data-dir` | 24.25 | 123.78 |
| `msedgewebview2.exe`（Renderer 渲染） | `webview-user-data-dir` | 27.17 | 88.85 |
| `msedgewebview2.exe`（GPU 进程） | `webview-user-data-dir` | 23.66 | 79.73 |
| `msedgewebview2.exe`（Utility 1） | `webview-user-data-dir` | 6.41 | 45.54 |
| `msedgewebview2.exe`（Utility 2） | `webview-user-data-dir` | 2.72 | 24.13 |
| `msedgewebview2.exe`（Crashpad） | `webview-user-data-dir` | 1.84 | 17.09 |

各轮末次采样与静置阶段均无常驻 `git.exe` 或 `conhost.exe` 子进程残留。
