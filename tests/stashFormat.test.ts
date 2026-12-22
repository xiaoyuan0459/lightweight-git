import assert from "node:assert/strict";
import test from "node:test";
import { formatStashDisplay, parseStashMessage } from "../src/utils/stashFormat.ts";

test("parseStashMessage extracts branch and subject from Git On and WIP on formats", () => {
  assert.deepEqual(parseStashMessage("On neusoft_2023: 1111"), {
    branch: "neusoft_2023",
    subject: "1111",
  });

  assert.deepEqual(parseStashMessage("WIP on main: 0112229 feat: login flow"), {
    branch: "main",
    subject: "feat: login flow",
  });

  assert.deepEqual(parseStashMessage("WIP on feature/ui: 0123456789abcdef"), {
    branch: "feature/ui",
    subject: "",
  });

  assert.deepEqual(parseStashMessage("WIP on (no branch): 1234567 detached edit"), {
    branch: null,
    subject: "detached edit",
  });

  // Custom `-m` numeric/hex message under `On ...` must NOT be stripped as a commit hash.
  assert.deepEqual(parseStashMessage("On main: 1234567"), {
    branch: "main",
    subject: "1234567",
  });

  assert.deepEqual(parseStashMessage("plain stash summary"), {
    branch: null,
    subject: "plain stash summary",
  });
});

test("formatStashDisplay hides stash@{N}, handles empty remarks, and prefers backend parsed fields", () => {
  assert.deepEqual(
    formatStashDisplay({
      reference: "stash@{0}",
      message: "On neusoft_2023: 20260908",
    }),
    {
      title: "20260908",
      branch: "neusoft_2023",
      isUnnamed: false,
    },
  );

  assert.deepEqual(
    formatStashDisplay({
      reference: "stash@{1}",
      message: "WIP on neusoft_2023: 0112229",
    }),
    {
      title: "未命名暂存",
      branch: "neusoft_2023",
      isUnnamed: true,
    },
  );

  assert.deepEqual(
    formatStashDisplay({
      reference: "stash@{2}",
      message: "raw message ignored when pre-parsed",
      branch: "dev",
      subject: "refactor stash pane",
    }),
    {
      title: "refactor stash pane",
      branch: "dev",
      isUnnamed: false,
    },
  );
});
