import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import test from "node:test";
import { meetsMemoryBudget } from "../scripts/memory-budget.mjs";

const windows = "PrivateWorkingSetSize (PROCESS_MEMORY_COUNTERS_EX2)";

function report() {
  return {
    environment: { os: "Windows_NT 10 (win32/x64)" },
    mode: "20-repos", visitAll: true, settleSeconds: 60, durationSeconds: 120, overallPass: true,
    rounds: Array.from({ length: 5 }, (_, i) => ({
      round: i + 1, verified: true, unverifiedReasons: [] as string[], primaryMetric: windows,
      p50MiB: 100, p95MiB: 200, maxMiB: 310, rawWsOrRssP95MiB: 490, maxProcesses: 7,
      passed200MiB: true, lastRoleBreakdown: [] as object[],
    })),
  };
}

test("replay the five Windows benchmarks, including both short runs and the shell", () => {
  const history = JSON.parse(readFileSync(new URL("./fixtures/windows-memory.json", import.meta.url), "utf8"));
  const results = history.runs.map(run => {
    const rounds = run.rounds.map(row => ({
      ...Object.fromEntries(history.roundColumns.map((key, i) => [key, row[i]])),
      primaryMetric: history.primaryMetric, verified: true, unverifiedReasons: [],
    }));
    return meetsMemoryBudget({
      ...run, environment: history.environment, fixtureProfile: run.profile,
      visitAll: run.mode === "20-repos", rounds,
    });
  });
  assert.deepEqual(results, [false, false, false, true, true]);
});

test("use each platform's own P95, independent of peak, raw RSS and optional role details", () => {
  for (const [os, metric] of [
    ["Windows_NT 10 (win32/x64)", windows],
    ["Linux 6 (linux/x64)", "smaps_rollup PSS"],
    ["Darwin 24 (darwin/arm64)", "physical footprint"],
  ]) {
    const data = report();
    data.environment.os = os;
    for (const r of data.rounds) r.primaryMetric = metric;
    assert.equal(meetsMemoryBudget(data), true);
    data.rounds[2].primaryMetric = "RSS";
    assert.equal(meetsMemoryBudget(data), false);
  }
  const data = report();
  for (const r of data.rounds) r.lastRoleBreakdown = [{ pid: 1, basis: "main-pid" }];
  assert.equal(meetsMemoryBudget(data), true);
});

test("a shell, a short run or unverified data cannot pass via the summary flags", () => {
  const data = report();
  for (const input of [
    null, {}, true, { ...data, mode: "empty-shell" }, { ...data, visitAll: false }, { ...data, visitAll: "false" },
    { ...data, fixtureProfile: "quick" }, { ...data, fixtureProfile: "unknown" },
    { ...data, settleSeconds: 59 }, { ...data, durationSeconds: 119 }, { ...data, environment: {} },
    { ...data, rounds: [] }, { ...data, rounds: data.rounds.slice(1) }, { ...data, rounds: new Array(5) },
  ]) assert.equal(meetsMemoryBudget(input), false);

  for (const invalid of [
    { round: 1 }, { verified: "true" }, { verified: false }, { unverifiedReasons: ["incomplete"] },
    { maxProcesses: 0 }, { maxProcesses: undefined }, { p50MiB: 201 }, { maxMiB: 199 },
    ...[NaN, Infinity, -1, 0, 200.001, null, undefined, "199"].map(p95MiB => ({ p95MiB })),
  ]) {
    const sample = report();
    Object.assign(sample.rounds[3], invalid);
    assert.equal(meetsMemoryBudget(sample), false);
  }
  assert.equal(meetsMemoryBudget({ ...data, rounds: [...data.rounds, null] }), false);
});

test("10,000 alternating boundary reports catch one bad round in every position", () => {
  const data = report();
  for (let i = 0; i < 10_000; i++) {
    const round = data.rounds[i % data.rounds.length];
    const pass = i % 2 === 0;
    round.p95MiB = pass ? 200 : 200.001;
    assert.equal(meetsMemoryBudget(data), pass);
    round.p95MiB = 200;
  }
});

test("the sampler rejects invalid counts before launching the application", () => {
  for (const args of [["--rounds", "0"], ["--duration", "NaN"], ["--settle", "-1"]]) {
    const result = spawnSync(process.execPath, ["scripts/measure-memory.mjs", ...args], { encoding: "utf8" });
    assert.equal(result.status, 1);
    assert.match(result.stderr, /Invalid settle, duration or round count/);
  }
});
