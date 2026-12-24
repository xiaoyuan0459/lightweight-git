import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { budget, meetsMemoryBudget } from "./memory-budget.mjs";

function parseArgs(argv) {
  const args = {
    bin: path.resolve("target/release", process.platform === "win32" ? "lightweight-git.exe" : "lightweight-git"),
    mode: "20-repos",
    reposFile: "",
    visitAll: false,
    settle: budget.settle,
    duration: budget.duration,
    rounds: budget.rounds,
    requirePass: false,
    out: path.resolve(process.cwd(), ".bench-output"),
  };
  for (let i = 0; i < argv.length; i += 1) {
    const k = argv[i];
    const v = argv[i + 1];
    if (k === "--bin" && v) { args.bin = path.resolve(v); i += 1; }
    else if (k === "--mode" && v) { args.mode = v; i += 1; }
    else if (k === "--repos-file" && v) { args.reposFile = path.resolve(v); i += 1; }
    else if (k === "--visit-all") { args.visitAll = true; }
    else if (k === "--require-pass") { args.requirePass = true; }
    else if (k === "--settle" && v) { args.settle = Number(v); i += 1; }
    else if (k === "--duration" && v) { args.duration = Number(v); i += 1; }
    else if (k === "--rounds" && v) { args.rounds = Number(v); i += 1; }
    else if (k === "--out" && v) { args.out = path.resolve(v); i += 1; }
    else throw new Error("Invalid or incomplete benchmark option");
  }
  if (!Number.isSafeInteger(args.settle) || args.settle < 0 ||
      !Number.isSafeInteger(args.duration) || args.duration < 1 ||
      !Number.isSafeInteger(args.rounds) || args.rounds < 1) {
    throw new Error("Invalid settle, duration or round count");
  }
  if (args.mode !== "empty-shell" && (args.mode !== "20-repos" || !args.reposFile)) {
    throw new Error("Expected --mode empty-shell or --mode 20-repos --repos-file <file>");
  }
  if (!args.bin || !fs.existsSync(args.bin)) {
    throw new Error(`Release binary not found: ${args.bin}`);
  }
  return args;
}

function readFixture(reposFile) {
  const repos = fs.readFileSync(reposFile, "utf8").split(/\r?\n/).map(s => s.trim()).filter(Boolean);
  const paths = repos.map(dir => fs.realpathSync(dir));
  if (new Set(paths).size !== 20 || paths.length !== 20 || paths.some(dir => !fs.existsSync(path.join(dir, ".git")))) {
    throw new Error("Expected 20 distinct local Git working trees");
  }
  const dir = path.dirname(reposFile);
  const file = path.join(dir, "fixture.json");
  if (!fs.existsSync(file)) return "unknown";
  const { profile, repos: names } = JSON.parse(fs.readFileSync(file, "utf8"));
  if (!["full", "quick"].includes(profile) || !Array.isArray(names) || names.length !== paths.length ||
      !names.every((name, i) => typeof name === "string" && name === path.basename(name) &&
        path.join(dir, name) === path.resolve(repos[i]))) return "unknown";
  return profile;
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function quantile(sorted, p) {
  if (sorted.length === 0) return 0;
  const idx = Math.min(sorted.length - 1, Math.max(0, Math.ceil(sorted.length * p) - 1));
  return sorted[idx];
}

function detectEnvironmentVersions() {
  let gitVersion = "unknown";
  let webviewVersion = "unknown";
  try {
    gitVersion = execFileSync("git", ["--version"], { encoding: "utf8" }).trim();
  } catch {
    // ignore
  }
  if (process.platform === "win32") {
    try {
      const reg = execFileSync(
        "powershell",
        [
          "-NoProfile",
          "-Command",
          "(Get-ItemProperty -Path 'HKLM:\\SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}','HKCU:\\SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}' -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty pv)",
        ],
        { encoding: "utf8" },
      ).trim();
      if (reg) webviewVersion = reg;
    } catch {
      // ignore
    }
  }
  return {
    os: `${os.type()} ${os.release()} (${process.platform}/${process.arch})`,
    gitVersion,
    webviewVersion,
  };
}

/**
 * Runs a single persistent PowerShell sampler over the entire round on Windows,
 * reading Win32 PROCESS_MEMORY_COUNTERS_EX2 (PrivateWorkingSetSize) via P/Invoke.
 */
function runWindowsRoundSampler(rootPid, webviewDir, durationSec) {
  const escapedDir = webviewDir.replace(/'/g, "''");
  const script = `
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

[StructLayout(LayoutKind.Sequential)]
public struct PROCESS_MEMORY_COUNTERS_EX2 {
  public uint cb;
  public uint PageFaultCount;
  public UIntPtr PeakWorkingSetSize;
  public UIntPtr WorkingSetSize;
  public UIntPtr QuotaPeakPagedPoolUsage;
  public UIntPtr QuotaPagedPoolUsage;
  public UIntPtr QuotaPeakNonPagedPoolUsage;
  public UIntPtr QuotaNonPagedPoolUsage;
  public UIntPtr PagefileUsage;
  public UIntPtr PeakPagefileUsage;
  public UIntPtr PrivateUsage;
  public UIntPtr PrivateWorkingSetSize;
  public ulong SharedCommitUsage;
}

public static class WinMem {
  [DllImport("kernel32.dll", SetLastError=true)]
  public static extern IntPtr OpenProcess(uint access, bool inherit, int pid);

  [DllImport("kernel32.dll", SetLastError=true)]
  public static extern bool CloseHandle(IntPtr hObject);

  [DllImport("psapi.dll", SetLastError=true)]
  public static extern bool GetProcessMemoryInfo(IntPtr hProcess, out PROCESS_MEMORY_COUNTERS_EX2 counters, uint cb);
}
"@

$root = ${rootPid}
$dirHint = '${escapedDir}'
$samples = @()

for ($i = 0; $i -lt ${durationSec}; $i++) {
  $procs = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CommandLine
  $byParent = @{}
  $procById = @{}
  foreach ($p in $procs) {
    $pidInt = [int]$p.ProcessId
    $procById[$pidInt] = $p
    $ppid = [int]$p.ParentProcessId
    if (-not $byParent.ContainsKey($ppid)) { $byParent[$ppid] = @() }
    $byParent[$ppid] += $pidInt
  }

  $seen = New-Object 'System.Collections.Generic.HashSet[int]'
  $basis = @{}
  $queue = New-Object 'System.Collections.Generic.Queue[int]'

  if ($procById.ContainsKey($root)) {
    $queue.Enqueue($root)
    $basis[$root] = 'main-pid'
  }
  foreach ($p in $procs) {
    $pidInt = [int]$p.ProcessId
    if ($p.CommandLine -and $p.CommandLine.Contains($dirHint)) {
      if (-not $basis.ContainsKey($pidInt)) {
        $basis[$pidInt] = 'webview-user-data-dir'
        $queue.Enqueue($pidInt)
      }
    }
  }

  while ($queue.Count -gt 0) {
    $cur = $queue.Dequeue()
    if ($seen.Add($cur) -and $byParent.ContainsKey($cur)) {
      foreach ($child in $byParent[$cur]) {
        if (-not $basis.ContainsKey($child)) { $basis[$child] = 'parent-tree' }
        $queue.Enqueue($child)
      }
    }
  }

  $privWs = [double]0
  $rawWs = [double]0
  $privBytes = [double]0
  $incomplete = $false
  $unverifiedReasons = @()
  $roles = @()

  foreach ($pidInt in $seen) {
    $h = [WinMem]::OpenProcess(0x0400 -bor 0x0010, $false, $pidInt)
    if ($h -eq [IntPtr]::Zero) {
      $winErr = [System.Runtime.InteropServices.Marshal]::GetLastWin32Error()
      if ($pidInt -ne $root -and $winErr -eq 87 -and (-not (Get-Process -Id $pidInt -ErrorAction SilentlyContinue))) {
        continue
      }
      $procName = if ($procById.ContainsKey($pidInt)) { $procById[$pidInt].Name } else { 'unknown' }
      $incomplete = $true
      $unverifiedReasons += "OpenProcess failed pid=$pidInt name=$procName err=$winErr"
      continue
    }
    try {
      $pmc = New-Object PROCESS_MEMORY_COUNTERS_EX2
      $pmc.cb = [uint32][System.Runtime.InteropServices.Marshal]::SizeOf($pmc)
      if ([WinMem]::GetProcessMemoryInfo($h, [ref]$pmc, $pmc.cb)) {
        $pws = [double]$pmc.PrivateWorkingSetSize.ToUInt64()
        $ws = [double]$pmc.WorkingSetSize.ToUInt64()
        $pu = [double]$pmc.PrivateUsage.ToUInt64()
        $privWs += $pws
        $rawWs += $ws
        $privBytes += $pu

        $info = $procById[$pidInt]
        $role = 'app'
        if ($info.CommandLine -and $info.CommandLine -match '--type=([^\\s"]+)') {
          $role = $Matches[1]
        } elseif ($info.Name) {
          $role = $info.Name
        }
        $roles += [pscustomobject]@{
          pid = $pidInt
          name = $info.Name
          role = $role
          basis = $basis[$pidInt]
          privWsMiB = [Math]::Round($pws / 1048576, 2)
          wsMiB = [Math]::Round($ws / 1048576, 2)
        }
      } else {
        $winErr = [System.Runtime.InteropServices.Marshal]::GetLastWin32Error()
        if ($pidInt -ne $root -and (-not (Get-Process -Id $pidInt -ErrorAction SilentlyContinue))) {
          continue
        }
        $procName = if ($procById.ContainsKey($pidInt)) { $procById[$pidInt].Name } else { 'unknown' }
        $incomplete = $true
        $unverifiedReasons += "GetProcessMemoryInfo failed pid=$pidInt name=$procName err=$winErr"
      }
    } finally {
      [void][WinMem]::CloseHandle($h)
    }
  }

  if (-not $seen.Contains($root)) { $unverifiedReasons += 'Missing main process' }
  if ($roles.role -notcontains 'renderer') { $unverifiedReasons += 'Missing WebView renderer' }
  $samples += [pscustomobject]@{
    verified = (($unverifiedReasons.Count -eq 0) -and (-not $incomplete))
    unverifiedReasons = $unverifiedReasons
    primaryMiB = [Math]::Round($privWs / 1048576, 3)
    rawSumMiB = [Math]::Round($rawWs / 1048576, 3)
    privateBytesMiB = [Math]::Round($privBytes / 1048576, 3)
    processCount = $roles.Count
    roles = $roles
  }
  if ($i -lt (${durationSec} - 1)) {
    Start-Sleep -Seconds 1
  }
}

[pscustomobject]@{
  primaryMetric = 'PrivateWorkingSetSize (PROCESS_MEMORY_COUNTERS_EX2)'
  samples = $samples
} | ConvertTo-Json -Compress -Depth 5
`;

  const tmpScript = path.join(os.tmpdir(), `lightweight-git-winmem-${rootPid}.ps1`);
  fs.writeFileSync(tmpScript, script, "utf8");
  try {
    const out = execFileSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", tmpScript], {
      encoding: "utf8",
      maxBuffer: 16 * 1024 * 1024,
    }).trim();
    return JSON.parse(out);
  } finally {
    fs.rmSync(tmpScript, { force: true });
  }
}

function sampleLinux(rootPid) {
  const procDirs = fs.readdirSync("/proc").filter((d) => /^\d+$/.test(d));
  const children = new Map();
  for (const pidStr of procDirs) {
    try {
      const stat = fs.readFileSync(`/proc/${pidStr}/stat`, "utf8");
      const rp = stat.lastIndexOf(")");
      const ppid = Number(stat.slice(rp + 2).trim().split(" ")[1]);
      if (!children.has(ppid)) children.set(ppid, []);
      children.get(ppid).push(Number(pidStr));
    } catch {
      // Process exited
    }
  }
  const seen = new Set();
  const queue = [rootPid];
  while (queue.length > 0) {
    const cur = queue.shift();
    if (seen.has(cur)) continue;
    seen.add(cur);
    for (const ch of children.get(cur) ?? []) queue.push(ch);
  }
  let pssKb = 0;
  let rssKb = 0;
  let verified = seen.size > 0;
  for (const pid of seen) {
    try {
      const smaps = fs.readFileSync(`/proc/${pid}/smaps_rollup`, "utf8");
      const pssMatch = smaps.match(/^Pss:\s+(\d+)/m);
      const rssMatch = smaps.match(/^Rss:\s+(\d+)/m);
      if (!pssMatch || !rssMatch) verified = false;
      pssKb += pssMatch ? Number(pssMatch[1]) : 0;
      rssKb += rssMatch ? Number(rssMatch[1]) : 0;
    } catch {
      verified = false;
    }
  }
  return {
    verified,
    primaryMetric: "smaps_rollup PSS",
    primaryMiB: Number((pssKb / 1024).toFixed(3)),
    rawSumMiB: Number((rssKb / 1024).toFixed(3)),
    processCount: seen.size,
  };
}

function sampleMacOS(rootPid) {
  const psOut = execFileSync("ps", ["-axo", "pid=,ppid=,rss=,comm="], { encoding: "utf8" });
  const rows = psOut
    .trim()
    .split("\n")
    .map((l) => l.trim().split(/\s+/))
    .filter((a) => a.length >= 4)
    .map((a) => ({ pid: Number(a[0]), ppid: Number(a[1]), rssKb: Number(a[2]), comm: a.slice(3).join(" ") }));

  const byParent = new Map();
  for (const r of rows) {
    if (!byParent.has(r.ppid)) byParent.set(r.ppid, []);
    byParent.get(r.ppid).push(r);
  }
  const seen = new Set();
  const queue = [rootPid];
  while (queue.length > 0) {
    const cur = queue.shift();
    if (seen.has(cur)) continue;
    seen.add(cur);
    for (const ch of byParent.get(cur) ?? []) queue.push(ch.pid);
  }

  let footprintBytes = 0;
  let rssKb = 0;
  let verified = true;
  for (const pid of seen) {
    const row = rows.find((r) => r.pid === pid);
    rssKb += row?.rssKb ?? 0;
    try {
      const fp = execFileSync("footprint", [String(pid)], { encoding: "utf8" });
      const m = fp.match(/phys_footprint:\s+([\d.]+)\s*(B|KB|MB|GB)/i);
      if (m) {
        const val = Number(m[1]);
        const unit = m[2].toUpperCase();
        const mult = unit === "GB" ? 1024 ** 3 : unit === "MB" ? 1024 ** 2 : unit === "KB" ? 1024 : 1;
        footprintBytes += val * mult;
      } else {
        verified = false;
      }
    } catch {
      verified = false;
    }
  }
  return {
    verified,
    primaryMetric: "physical footprint",
    primaryMiB: Number((footprintBytes / 1048576).toFixed(3)),
    rawSumMiB: Number((rssKb / 1024).toFixed(3)),
    processCount: seen.size,
  };
}

function killTree(pid) {
  if (!pid) return;
  if (process.platform === "win32") {
    try {
      execFileSync("taskkill", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore" });
    } catch {
      // ignore if already exited
    }
  } else {
    try {
      process.kill(pid, "SIGKILL");
    } catch {
      // ignore
    }
  }
}

async function cleanupDirWithRetry(dir) {
  for (let i = 0; i < 6; i += 1) {
    try {
      fs.rmSync(dir, { recursive: true, force: true });
      return;
    } catch {
      await sleep(350);
    }
  }
}

async function runRound(opts, roundIndex) {
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), `lightweight-git-bench-r${roundIndex}-`));
  const webviewDir = path.join(dataDir, "webview");
  const env = {
    ...process.env,
    LIGHTWEIGHT_GIT_DATA_DIR: dataDir,
  };
  delete env.LIGHTWEIGHT_GIT_SEED_REPOS_FILE;
  delete env.LIGHTWEIGHT_GIT_BENCH_VISIT_ALL;
  if (opts.mode === "20-repos" && opts.reposFile) {
    env.LIGHTWEIGHT_GIT_SEED_REPOS_FILE = opts.reposFile;
  }
  if (opts.visitAll) {
    env.LIGHTWEIGHT_GIT_BENCH_VISIT_ALL = "1";
  }

  const child = spawn(opts.bin, [], { env, stdio: "ignore" });
  const primarySamples = [];
  const rawSamples = [];
  let maxProcs = 0;
  let verified = true;
  const unverifiedReasonsSet = new Set();
  let primaryMetric = "";
  let lastRoleBreakdown = [];

  try {
    await sleep(opts.settle * 1000);
    if (process.platform === "win32") {
      const res = runWindowsRoundSampler(child.pid, webviewDir, opts.duration);
      primaryMetric = res.primaryMetric;
      const list = Array.isArray(res.samples) ? res.samples : [res.samples];
      for (const s of list) {
        if (!s || !s.verified) {
          verified = false;
          for (const reason of s?.unverifiedReasons ?? []) {
            unverifiedReasonsSet.add(reason);
          }
        }
        if (s) {
          primarySamples.push(s.primaryMiB);
          rawSamples.push(s.rawSumMiB);
          maxProcs = Math.max(maxProcs, s.processCount ?? 0);
          if (Array.isArray(s.roles) && s.roles.length > 0) {
            lastRoleBreakdown = s.roles;
          }
        }
      }
    } else {
      for (let s = 0; s < opts.duration; s += 1) {
        const sample = process.platform === "linux" ? sampleLinux(child.pid) : sampleMacOS(child.pid);
        if (!sample.verified) verified = false;
        if (sample.primaryMetric) primaryMetric = sample.primaryMetric;
        primarySamples.push(sample.primaryMiB);
        rawSamples.push(sample.rawSumMiB);
        maxProcs = Math.max(maxProcs, sample.processCount ?? 0);
        await sleep(1000);
      }
    }
  } finally {
    if (child.exitCode === null && child.signalCode === null) killTree(child.pid);
    await sleep(400);
    await cleanupDirWithRetry(dataDir);
  }

  if (primarySamples.length !== opts.duration ||
      ![...primarySamples, ...rawSamples].every(value => Number.isFinite(value) && value > 0)) {
    verified = false;
    unverifiedReasonsSet.add("Missing or invalid memory samples");
  }
  const sorted = [...primarySamples].sort((a, b) => a - b);
  const rawSorted = [...rawSamples].sort((a, b) => a - b);
  const p50 = quantile(sorted, 0.5);
  const p95 = quantile(sorted, 0.95);
  const maxMiB = sorted.length > 0 ? sorted[sorted.length - 1] : 0;
  const rawP95 = quantile(rawSorted, 0.95);

  return {
    round: roundIndex,
    verified,
    unverifiedReasons: [...unverifiedReasonsSet],
    primaryMetric,
    p50MiB: p50,
    p95MiB: p95,
    maxMiB,
    rawWsOrRssP95MiB: rawP95,
    maxProcesses: maxProcs,
    passed200MiB: verified && p95 <= budget.limitMiB,
    lastRoleBreakdown,
  };
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const fixtureProfile = opts.mode === "20-repos" ? readFixture(opts.reposFile) : null;
  fs.mkdirSync(opts.out, { recursive: true });
  const envVersions = detectEnvironmentVersions();
  const rounds = [];
  for (let r = 1; r <= opts.rounds; r += 1) {
    console.log(`[bench] running round ${r}/${opts.rounds} (${opts.mode})...`);
    rounds.push(await runRound(opts, r));
  }

  const report = {
    environment: envVersions,
    fixtureProfile,
    mode: opts.mode,
    visitAll: opts.visitAll,
    settleSeconds: opts.settle,
    durationSeconds: opts.duration,
    rounds,
  };
  const overallPass = meetsMemoryBudget(report);
  report.overallPass = overallPass;
  if (opts.requirePass && !overallPass) process.exitCode = 1;
  fs.writeFileSync(path.join(opts.out, "report.json"), JSON.stringify(report, null, 2));

  const mdLines = [
    `# Lightweight Git 内存基线报告 (${envVersions.os})`,
    "",
    `- Git: \`${envVersions.gitVersion}\` · WebView2: \`${envVersions.webviewVersion}\``,
    `- \`${opts.mode}\` · ${fixtureProfile ?? "shell"} · visitAll=${opts.visitAll} · 静置 ${opts.settle}s · 采样 ${opts.duration}s · ${opts.rounds} 轮`,
    `- 完整基准 **${overallPass ? "通过" : "未达标或证据不足"}**`,
    "",
    `| 轮次 | 主指标 | 中位数 (MiB) | P95 (MiB) | 最大值 (MiB) | 原始WS/RSS P95 (MiB) | 进程数 | 单轮 P95 ≤ ${budget.limitMiB} MiB |`,
    "| ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |",
    ...rounds.map(
      (r) =>
        `| ${r.round} | ${r.primaryMetric} | ${r.p50MiB.toFixed(2)} | ${r.p95MiB.toFixed(2)} | ${r.maxMiB.toFixed(2)} | ${r.rawWsOrRssP95MiB.toFixed(2)} | ${r.maxProcesses} | ${r.verified ? (r.passed200MiB ? "通过" : "超标") : "未验证"} |`,
    ),
  ];
  fs.writeFileSync(path.join(opts.out, "report.md"), mdLines.join("\n") + "\n");
  console.log(mdLines.join("\n"));
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
