import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

const { version } = JSON.parse(readFileSync("package.json", "utf8"));
const { productName } = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));

for (const [platform, arch, bundles] of [
  ["windows", "x64", { nsis: "_x64-setup.exe", msi: "_x64_zh-CN.msi" }],
  ["macos", "aarch64", { dmg: "_aarch64.dmg" }],
  ["macos", "x64", { dmg: "_x64.dmg" }],
  ["linux", "x86_64", { deb: "_amd64.deb", appimage: "_amd64.AppImage", rpm: "-1.x86_64.rpm" }],
] as const) {
  test(`release staging rejects stale installers and picks the current ${platform} ${arch} artifacts`, t => {
    const root = mkdtempSync(join(tmpdir(), "lightweight-git-release-"));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const out = join(root, "out");
    const run = () => spawnSync(process.execPath, [
      "scripts/stage-release-assets.mjs", "--platform", platform, "--arch", arch, "--target-dir", root, "--out", out,
    ], { encoding: "utf8" });
    writeFileSync(join(root, platform === "windows" ? "lightweight-git.exe" : "lightweight-git"), "current");
    for (const [dir, suffix] of Object.entries(bundles)) {
      const path = join(root, "bundle", dir);
      mkdirSync(path, { recursive: true });
      writeFileSync(join(path, "Rebased Lite_0.1.0" + suffix), "stale");
      writeFileSync(join(path, productName + "_99.0.0" + suffix), "stale");
      if (dir === "dmg") {
        const other = arch === "x64" ? "aarch64" : "x64";
        writeFileSync(join(path, `${productName}_${version}_${other}.dmg`), "wrong architecture");
      }
    }
    const missing = run();
    assert.equal(missing.status, 1);
    assert.match(missing.stderr, /Expected one/);
    for (const [dir, suffix] of Object.entries(bundles)) {
      const name = productName + (dir === "rpm" ? "-" : "_") + version + suffix;
      writeFileSync(join(root, "bundle", dir, name), "current");
    }
    const result = run();
    assert.equal(result.status, 0, result.stderr);
    const names = readdirSync(out);
    assert.equal(names.length, Object.keys(bundles).length + 1);
    for (const file of names) assert.equal(readFileSync(join(out, file), "utf8"), "current");
  });
}
