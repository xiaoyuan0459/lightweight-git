import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const read = file => readFileSync(file, "utf8");
const tracked = execFileSync("git", ["ls-files", "--cached", "--ignored", "--exclude-from=.gitignore"], {
  encoding: "utf8",
});
assert.equal(tracked, "", "Generated files or local state are tracked. Check git ls-files -ci --exclude-from=.gitignore");

const { packages } = JSON.parse(execFileSync("cargo", ["metadata", "--locked", "--no-deps", "--format-version=1"], {
  encoding: "utf8",
}));
const { version } = JSON.parse(read("package.json"));
assert.equal(JSON.parse(read("src-tauri/tauri.conf.json")).version, version);
assert.equal(packages.find(pkg => pkg.name === "lightweight-git")?.version, version);
assert.ok(read("CHANGELOG.md").split(/\r?\n/).some(line => line.startsWith(`## [${version}]`)),
  `Missing release notes for ${version}`);

for (const pkg of packages) {
  for (const dep of pkg.dependencies) {
    assert.ok(!["git2", "libgit2-sys", "gix"].includes(dep.name), `${pkg.name}: use system Git instead of ${dep.name}`);
  }
}
