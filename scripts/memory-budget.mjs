export const budget = Object.freeze({ settle: 60, duration: 120, rounds: 5, limitMiB: 200 });

const metrics = {
  win32: "PrivateWorkingSetSize (PROCESS_MEMORY_COUNTERS_EX2)",
  darwin: "physical footprint",
  linux: "smaps_rollup PSS",
};

const positive = value => Number.isFinite(value) && value > 0;

export function meetsMemoryBudget(report) {
  if (report?.mode !== "20-repos" || report.visitAll !== true ||
      ("fixtureProfile" in report && report.fixtureProfile !== "full") ||
      !Number.isSafeInteger(report.settleSeconds) || report.settleSeconds < budget.settle ||
      !Number.isSafeInteger(report.durationSeconds) || report.durationSeconds < budget.duration ||
      !Array.isArray(report.rounds) || report.rounds.length < budget.rounds) return false;

  const os = report.environment?.os;
  const platform = typeof os === "string" && os.match(/\((win32|linux|darwin)\/[^()\s]+\)$/)?.[1];
  if (!platform) return false;

  // Check every slot, including holes. The sampled P95 is independent of peak and raw RSS.
  for (const [i, round] of report.rounds.entries()) {
    if (round?.round !== i + 1 || round.verified !== true || round.primaryMetric !== metrics[platform] ||
        !Array.isArray(round.unverifiedReasons) || round.unverifiedReasons.length !== 0 ||
        !Number.isSafeInteger(round.maxProcesses) || round.maxProcesses <= 0 ||
        !positive(round.rawWsOrRssP95MiB) || !positive(round.p50MiB) || !positive(round.p95MiB) ||
        !positive(round.maxMiB) || round.p50MiB > round.p95MiB || round.p95MiB > round.maxMiB ||
        round.p95MiB > budget.limitMiB) return false;
  }
  return true;
}
