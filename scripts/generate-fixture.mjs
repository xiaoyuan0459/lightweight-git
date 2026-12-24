import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

function parseArgs(argv) {
  const args = {
    profile: "quick",
    out: path.resolve(process.cwd(), ".bench-fixture"),
    seed: 20261214,
  };
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--profile" && argv[i + 1]) {
      args.profile = argv[i + 1];
      i += 1;
    } else if (argv[i] === "--out" && argv[i + 1]) {
      args.out = path.resolve(argv[i + 1]);
      i += 1;
    } else if (argv[i] === "--seed" && argv[i + 1]) {
      args.seed = Number(argv[i + 1]) || 20261214;
      i += 1;
    }
  }
  return args;
}

function mulberry32(seed) {
  let a = seed >>> 0;
  return function next() {
    let t = (a += 0x6d2b79f5);
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function runGit(cwd, args, input = null) {
  const res = spawnSync("git", args, {
    cwd,
    input,
    encoding: input === null ? "utf8" : undefined,
    maxBuffer: 64 * 1024 * 1024,
    env: {
      ...process.env,
      GIT_CONFIG_NOSYSTEM: "1",
      GIT_CONFIG_GLOBAL: process.platform === "win32" ? "NUL" : "/dev/null",
      GIT_TERMINAL_PROMPT: "0",
    },
  });
  if (res.status !== 0) {
    const errText = res.stderr ? res.stderr.toString() : `exit ${res.status}`;
    throw new Error(`git ${args.join(" ")} failed in ${cwd}: ${errText}`);
  }
}

function fastImportRepo(repoDir, commitCount, fileCount, withMerges, rng) {
  fs.mkdirSync(repoDir, { recursive: true });
  runGit(repoDir, ["init", "-b", "main"]);
  runGit(repoDir, ["config", "user.name", "Fixture Bot"]);
  runGit(repoDir, ["config", "user.email", "fixture@example.com"]);
  runGit(repoDir, ["config", "core.autocrlf", "false"]);
  runGit(repoDir, ["config", "commit.gpgsign", "false"]);

  const lines = [];
  const baseTs = 1700000000;

  // Initial commit populates `fileCount` tracked files.
  lines.push("commit refs/heads/main");
  lines.push("mark :1");
  lines.push(`committer Fixture Bot <fixture@example.com> ${baseTs} +0000`);
  const initMsg = "initial tree\n";
  lines.push(`data ${Buffer.byteLength(initMsg)}`);
  lines.push(initMsg);

  for (let f = 0; f < fileCount; f += 1) {
    const rel = `src/mod_${String(Math.floor(f / 50)).padStart(3, "0")}/file_${String(f).padStart(5, "0")}.txt`;
    const body = `seed-${f}-${Math.floor(rng() * 100000)}\n`;
    lines.push(`M 100644 inline ${rel}`);
    lines.push(`data ${Buffer.byteLength(body)}`);
    lines.push(body);
  }

  let mark = 1;
  let topicMark = null;
  for (let c = 2; c <= commitCount; c += 1) {
    const ts = baseTs + c * 60;
    if (withMerges && c === 50) {
      topicMark = c;
      lines.push("commit refs/heads/topic");
      lines.push(`mark :${c}`);
      lines.push(`committer Topic Dev <topic@example.com> ${ts} +0000`);
      const m = `topic branch commit ${c}\n`;
      lines.push(`data ${Buffer.byteLength(m)}`);
      lines.push(m);
      lines.push(`from :${mark}`);
      const tb = `topic-data-${c}\n`;
      lines.push("M 100644 inline topic_feature.txt");
      lines.push(`data ${Buffer.byteLength(tb)}`);
      lines.push(tb);
      continue;
    }

    lines.push("commit refs/heads/main");
    lines.push(`mark :${c}`);
    lines.push(`committer Fixture Bot <fixture@example.com> ${ts} +0000`);
    const msg = `commit #${c} update\n`;
    lines.push(`data ${Buffer.byteLength(msg)}`);
    lines.push(msg);
    lines.push(`from :${mark}`);
    if (topicMark !== null && c === 75) {
      lines.push(`merge :${topicMark}`);
      topicMark = null;
    }

    const fileIdx = Math.floor(rng() * fileCount);
    const rel = `src/mod_${String(Math.floor(fileIdx / 50)).padStart(3, "0")}/file_${String(fileIdx).padStart(5, "0")}.txt`;
    const payload = `seed-${fileIdx}-rev-${c}\n`;
    lines.push(`M 100644 inline ${rel}`);
    lines.push(`data ${Buffer.byteLength(payload)}`);
    lines.push(payload);
    mark = c;
  }

  const stream = Buffer.from(lines.join("\n") + "\n", "utf8");
  runGit(repoDir, ["fast-import", "--quiet"], stream);
  runGit(repoDir, ["checkout", "-f", "main"]);
}

function addActiveChanges(repoDir, dirtyCount) {
  // Chinese path + spaces
  const cnDir = path.join(repoDir, "中文 目录");
  fs.mkdirSync(cnDir, { recursive: true });
  fs.writeFileSync(path.join(cnDir, "变更 说明.txt"), "initial\n", "utf8");
  fs.writeFileSync(path.join(repoDir, "rename_src.txt"), "rename payload\n", "utf8");
  fs.writeFileSync(path.join(repoDir, "asset.bin"), Buffer.from([1, 2, 3, 4]));
  runGit(repoDir, ["add", "中文 目录/变更 说明.txt", "rename_src.txt", "asset.bin"]);
  runGit(repoDir, ["commit", "-m", "add chinese, rename candidate, and binary"]);

  // Working changes: Chinese edit, rename, binary edit, untracked dir, plus numbered edits.
  fs.writeFileSync(path.join(cnDir, "变更 说明.txt"), "initial\nupdated line\n", "utf8");
  runGit(repoDir, ["mv", "rename_src.txt", "rename_dst.txt"]);
  fs.writeFileSync(path.join(repoDir, "asset.bin"), Buffer.from([0, 9, 8, 0, 255]));
  const untrackedDir = path.join(repoDir, "untracked_bundle");
  fs.mkdirSync(untrackedDir, { recursive: true });
  fs.writeFileSync(path.join(untrackedDir, "notes.txt"), "untracked file in directory\n", "utf8");

  for (let i = 0; i < Math.max(0, dirtyCount - 4); i += 1) {
    const rel = `src/mod_000/file_${String(i).padStart(5, "0")}.txt`;
    const abs = path.join(repoDir, rel);
    if (fs.existsSync(abs)) {
      fs.appendFileSync(abs, `dirty-edit-${i}\n`, "utf8");
    }
  }
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (!["quick", "full"].includes(opts.profile)) throw new Error("Expected --profile quick or full");
  if (fs.existsSync(opts.out) && fs.readdirSync(opts.out).length) {
    throw new Error("Fixture output must be empty. Choose a new --out directory.");
  }
  const isFull = opts.profile === "full";
  const coldCommits = isFull ? 1000 : 50;
  const coldFiles = isFull ? 1000 : 64;
  const activeCommits = isFull ? 50000 : 500;
  const activeFiles = isFull ? 10000 : 200;
  const activeDirty = isFull ? 50 : 12;

  fs.mkdirSync(opts.out, { recursive: true });
  const rng = mulberry32(opts.seed);
  const manifest = [];

  const activeDir = path.join(opts.out, "repo-00-active");
  console.log(`[fixture] generating active repo (${activeCommits} commits, ${activeFiles} files)...`);
  fastImportRepo(activeDir, activeCommits, activeFiles, true, rng);
  addActiveChanges(activeDir, activeDirty);
  manifest.push(activeDir);

  for (let i = 1; i < 20; i += 1) {
    const dir = path.join(opts.out, `repo-${String(i).padStart(2, "0")}`);
    fastImportRepo(dir, coldCommits, coldFiles, false, rng);
    manifest.push(dir);
  }

  const reposFile = path.join(opts.out, "repos.txt");
  fs.writeFileSync(reposFile, manifest.join("\n") + "\n", "utf8");
  fs.writeFileSync(path.join(opts.out, "fixture.json"), JSON.stringify({
    profile: opts.profile, seed: opts.seed, repos: manifest.map(dir => path.basename(dir)),
  }));
  console.log(`[fixture] created 20 repositories under ${opts.out}`);
  console.log(`[fixture] manifest written to ${reposFile}`);
}

main();
