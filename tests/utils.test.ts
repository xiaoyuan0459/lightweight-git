import assert from "node:assert/strict";
import test from "node:test";
import { reformatCommitMessage } from "../src/utils/commitFormat.ts";
import { canRecordCombo, displayCombo, formatCombo, isPlainKey } from "../src/utils/shortcutKeys.ts";
import { buildCompactFileTree, collectFolderKeys, flattenFileTree } from "../src/utils/fileTree.ts";
import { applyHighlightRanges, computeIntralineDiff } from "../src/utils/intralineDiff.ts";
import { markOverlayDismissed, wasOverlayJustDismissed } from "../src/utils/overlayGuard.ts";
import { tokenizeLine } from "../src/utils/syntaxHighlight.ts";
import {
  appendCappedCommits,
  computeStatusSignature,
  MAX_LOADED_LOG_COMMITS,
  resolveDraftOnStatusRefresh,
  resolveInitialRepoId,
  shouldFlushDraftBeforeBranchChange,
} from "../src/utils/workspaceState.ts";

test("shortcut recording preserves modifiers, ignores IME and keeps common editing keys free", () => {
  const enter = { key: "Enter", keyCode: 13, isComposing: false } as KeyboardEvent;
  assert.equal(isPlainKey(enter), true);
  assert.equal(formatCombo({ ...enter, ctrlKey: true, shiftKey: true }), "Ctrl+Shift+Enter");
  for (const change of [{ key: "Control" }, { keyCode: 229 }, { isComposing: true }, { getModifierState: () => true }]) {
    assert.equal(formatCombo({ ...enter, ctrlKey: true, ...change }), "");
  }
  for (const change of [{ ctrlKey: true }, { defaultPrevented: true }, { metaKey: true }, { isComposing: true }, { keyCode: 229 }]) {
    assert.equal(isPlainKey({ ...enter, ...change }), false);
  }
  for (const key of ["a", "Shift+K", "Escape", "Ctrl+Escape", "Alt+F4", "Meta+Q", "Ctrl+V", "Meta+Shift+Z", "Tab"]) {
    assert.equal(canRecordCombo(key), false, key);
  }
  for (const key of ["Ctrl+Shift+Enter", "Ctrl+Tab", "F1", "Shift+F7", "Alt+M", "Meta+,"]) {
    assert.equal(canRecordCombo(key), true, key);
  }
});

test("macOS Option and shifted digits map back to the shortcut key", () => {
  assert.equal(formatCombo({ altKey: true, key: "µ", code: "KeyM" } as KeyboardEvent), "Alt+M");
  assert.equal(formatCombo({ altKey: true, key: "Dead", code: "KeyU" } as KeyboardEvent), "Alt+U");
  assert.equal(formatCombo({ altKey: true, key: "º", code: "Digit0" } as KeyboardEvent), "Alt+0");
  assert.equal(formatCombo({ ctrlKey: true, shiftKey: true, key: "!", code: "Digit1" } as KeyboardEvent), "Ctrl+Shift+1");
  assert.equal(displayCombo("Meta+Alt+D", true), "Cmd+Option+D");
  assert.equal(displayCombo("Alt+Shift+ArrowLeft", false), "Alt+Shift+←");
});

test("tokenizeLine classifies Rust keywords, types, functions, strings, numbers, and comments", () => {
  const line = 'pub fn parse(x: RepoState) -> u64 { let msg = "ok"; return 42; // done';
  const tokens = tokenizeLine(line, "crates/git-core/src/log.rs");

  assert.equal(tokens.map((t) => t.text).join(""), line);
  assert.ok(tokens.some((t) => t.text === "pub" && t.cls === "syn-kw"));
  assert.ok(tokens.some((t) => t.text === "parse" && t.cls === "syn-fn"));
  assert.ok(tokens.some((t) => t.text === "RepoState" && t.cls === "syn-type"));
  assert.ok(tokens.some((t) => t.text === '"ok"' && t.cls === "syn-str"));
  assert.ok(tokens.some((t) => t.text === "42" && t.cls === "syn-num"));
  assert.ok(tokens.some((t) => t.text === "// done" && t.cls === "syn-cmt"));
});

test("tokenizeLine handles TypeScript, Python, unknown extensions, and long-line guard", () => {
  const tsLine = "const s = `hi`; /* note */";
  const tsTokens = tokenizeLine(tsLine, "src/App.vue");
  assert.equal(tsTokens.map((t) => t.text).join(""), tsLine);
  assert.ok(tsTokens.some((t) => t.text === "`hi`" && t.cls === "syn-str"));
  assert.ok(tsTokens.some((t) => t.text === "/* note */" && t.cls === "syn-cmt"));

  const pyLine = "def run(): # comment";
  const pyTokens = tokenizeLine(pyLine, "script.py");
  assert.ok(pyTokens.some((t) => t.text === "def" && t.cls === "syn-kw"));
  assert.ok(pyTokens.some((t) => t.text === "# comment" && t.cls === "syn-cmt"));

  const plain = tokenizeLine("plain <script> text", "notes.unknownext");
  assert.deepEqual(plain, [{ text: "plain <script> text", cls: null }]);

  const huge = "a".repeat(805);
  assert.deepEqual(tokenizeLine(huge, "main.rs"), [{ text: huge, cls: null }]);
});

test("reformatCommitMessage wraps body at 72 chars and preserves trailers and code fences", () => {
  const raw = [
    "feat: add intraline diff   ",
    "This paragraph has many words so it should wrap cleanly across multiple lines without exceeding seventy two columns in the formatted output.",
    "",
    "- bullet item with enough text to wrap cleanly with matching hanging indentation across two lines",
    "",
    "```ts",
    "const veryLongUnwrappedCodeLineInFence = 'should stay completely untouched even over seventy two chars';",
    "```",
    "",
    "Signed-off-by: Dev <dev@example.com>",
  ].join("\r\n");

  const formatted = reformatCommitMessage(raw);
  const lines = formatted.split("\n");

  assert.equal(lines[0], "feat: add intraline diff");
  assert.equal(lines[1], "");
  assert.ok(lines[2].length <= 72);
  assert.ok(lines[3].length <= 72);
  assert.ok(formatted.includes("const veryLongUnwrappedCodeLineInFence = 'should stay completely untouched even over seventy two chars';"));
  assert.equal(lines[lines.length - 1], "Signed-off-by: Dev <dev@example.com>");
  assert.ok(!formatted.includes("\r"));
});

test("computeIntralineDiff highlights changed words and respects length cap", () => {
  const single = computeIntralineDiff("const count = 1;", "const count = 42;");
  assert.deepEqual(single.oldRanges, [{ start: 14, end: 15 }]);
  assert.deepEqual(single.newRanges, [{ start: 14, end: 16 }]);

  const multi = computeIntralineDiff("fn read_old(a: i32, b: u32)", "fn read_new(a: i64, b: u32)");
  assert.deepEqual(
    multi.oldRanges.map((r) => "fn read_old(a: i32, b: u32)".slice(r.start, r.end)),
    ["old", "i32"],
  );
  assert.deepEqual(
    multi.newRanges.map((r) => "fn read_new(a: i64, b: u32)".slice(r.start, r.end)),
    ["new", "i64"],
  );

  const wholeWord = computeIntralineDiff("call(alpha, 1)", "invoke(alpha, 2)");
  assert.deepEqual(
    wholeWord.oldRanges.map((r) => "call(alpha, 1)".slice(r.start, r.end)),
    ["call", "1"],
  );
  assert.deepEqual(
    wholeWord.newRanges.map((r) => "invoke(alpha, 2)".slice(r.start, r.end)),
    ["invoke", "2"],
  );

  assert.deepEqual(computeIntralineDiff("same", "same"), { oldRanges: [], newRanges: [] });
  assert.deepEqual(computeIntralineDiff("x".repeat(605), "y".repeat(605)), { oldRanges: [], newRanges: [] });
});

test("applyHighlightRanges splits syntax tokens without altering line text", () => {
  const line = "const count = 42;";
  const tokens = tokenizeLine(line, "demo.ts");
  const { newRanges } = computeIntralineDiff("const count = 1;", line);
  const combined = applyHighlightRanges(tokens, newRanges, "word-add");

  assert.equal(combined.map((s) => s.text).join(""), line);
  assert.ok(combined.some((s) => s.text === "42" && s.cls === "syn-num word-add"));
  assert.ok(combined.some((s) => s.text === "const" && s.cls === "syn-kw"));
});

test("formal frontend invariants: Rust lifetimes, decimal method, markdown apostrophe, UTF-16 surrogates, nested bullets", () => {
  // 1. Rust lifetime `'a` must NOT swallow the rest of the line as a string literal.
  const rustLine = "fn get<'a>(s: &'a str) -> &'a str { return s; }";
  const rustToks = tokenizeLine(rustLine, "lib.rs");
  assert.equal(rustToks.map((t) => t.text).join(""), rustLine);
  assert.ok(rustToks.some((t) => t.text === "return" && t.cls === "syn-kw"));

  // 2. Method call on integer literal `10.abs()` must NOT consume `.abs` into the number.
  const numToks = tokenizeLine("let x = 10.abs();", "main.rs");
  assert.ok(numToks.some((t) => t.text === "10" && t.cls === "syn-num"));
  assert.ok(numToks.some((t) => t.text === "abs" && t.cls === "syn-fn"));

  // 3. Markdown prose apostrophe `don't` must NOT turn the rest of the line into a string.
  const mdToks = tokenizeLine("We don't break prose.", "README.md");
  assert.ok(!mdToks.some((t) => t.cls === "syn-str"));

  // 4. UTF-16 surrogate pairs (emoji) must NEVER be split mid-codepoint by computeIntralineDiff.
  const oldEmoji = "status: 😀 ok";
  const newEmoji = "status: 😁 ok";
  const emojiDiff = computeIntralineDiff(oldEmoji, newEmoji);
  const oldSlice = oldEmoji.slice(emojiDiff.oldRanges[0].start, emojiDiff.oldRanges[0].end);
  const newSlice = newEmoji.slice(emojiDiff.newRanges[0].start, emojiDiff.newRanges[0].end);
  assert.equal(oldSlice, "😀");
  assert.equal(newSlice, "😁");

  // 5. reformatCommitMessage preserves nested bullet indentation and only treats trailing block as trailers.
  const msg = [
    "fix: wrap body cleanly",
    "",
    "Note: This mid-body line has a colon and enough words that it must wrap cleanly rather than being misclassified as a git trailer.",
    "",
    "  - nested bullet item with plenty of text so hanging indentation preserves the two leading spaces",
    "",
    "Co-authored-by: Dev <dev@example.com>",
  ].join("\n");
  const out = reformatCommitMessage(msg).split("\n");
  assert.ok(out.some((l) => l.startsWith("    ")), "nested bullet continuation must preserve 4-space hanging indent");
  assert.ok(out[2].length <= 72, "mid-body Note: paragraph must wrap");
  assert.equal(out[out.length - 1], "Co-authored-by: Dev <dev@example.com>");
});

test("workspaceState handles branch draft isolation, status signature, log cap, and initial active repo", () => {
  assert.equal(shouldFlushDraftBeforeBranchChange("main", "feature/alpha", true), true);
  assert.equal(shouldFlushDraftBeforeBranchChange("main", "feature/alpha", false), false);
  assert.equal(shouldFlushDraftBeforeBranchChange("main", "main", true), false);

  const switchedToEmptyBranch = resolveDraftOnStatusRefresh({
    prevBranch: "main",
    nextBranch: "feature/alpha",
    currentMessage: "wip on main",
    currentAmend: true,
    draftDirty: true,
    loadedDraft: null,
  });
  assert.deepEqual(switchedToEmptyBranch, {
    shouldUpdateEditor: true,
    nextMessage: "",
    nextAmend: false,
    clearSavedNonAmend: true,
    nextDraftDirty: false,
  });

  const switchedBackToMain = resolveDraftOnStatusRefresh({
    prevBranch: "feature/alpha",
    nextBranch: "main",
    currentMessage: "",
    currentAmend: false,
    draftDirty: false,
    loadedDraft: { message: "wip on main", amend: true },
  });
  assert.deepEqual(switchedBackToMain, {
    shouldUpdateEditor: true,
    nextMessage: "wip on main",
    nextAmend: true,
    clearSavedNonAmend: true,
    nextDraftDirty: false,
  });

  const externalSwitchWhenClean = resolveDraftOnStatusRefresh({
    prevBranch: "main",
    nextBranch: "topic",
    currentMessage: "",
    currentAmend: false,
    draftDirty: false,
    loadedDraft: { message: "topic draft", amend: false },
  });
  assert.equal(externalSwitchWhenClean.shouldUpdateEditor, true);
  assert.equal(externalSwitchWhenClean.nextMessage, "topic draft");

  const sameBranchTyping = resolveDraftOnStatusRefresh({
    prevBranch: "main",
    nextBranch: "main",
    currentMessage: "typing now",
    currentAmend: false,
    draftDirty: true,
    loadedDraft: { message: "old draft", amend: false },
  });
  assert.equal(sameBranchTyping.shouldUpdateEditor, false);
  assert.equal(sameBranchTyping.nextDraftDirty, true);

  const baseStatus = {
    branchOid: "abc",
    branchHead: "main",
    detached: false,
    unborn: false,
    upstream: null,
    ahead: 0,
    behind: 0,
    ongoingOp: "none",
    entries: [{
      path: "a.txt",
      origPath: null,
      indexStatus: "unmodified" as const,
      worktreeStatus: "modified" as const,
      isStaged: false,
      isUnstaged: true,
      isMixed: false,
      isUntracked: false,
      isConflict: false,
    }],
  };
  assert.equal(computeStatusSignature({ ...baseStatus, stateFingerprint: "fp-1" }), "fp-1");
  assert.notEqual(
    computeStatusSignature({ ...baseStatus, stateFingerprint: "fp-1" }),
    computeStatusSignature({ ...baseStatus, stateFingerprint: "fp-2" }),
  );
  assert.notEqual(
    computeStatusSignature(baseStatus),
    computeStatusSignature({ ...baseStatus, branchHead: "feature/alpha" }),
  );

  assert.equal(MAX_LOADED_LOG_COMMITS, 4000);
  const under = appendCappedCommits([1, 2], [3], false, 5);
  assert.deepEqual(under, { commits: [1, 2, 3], capped: false, hasMore: false });
  const cappedByMore = appendCappedCommits([1, 2], [3, 4], true, 4);
  assert.deepEqual(cappedByMore, { commits: [1, 2, 3, 4], capped: true, hasMore: false });
  const cappedByOverflow = appendCappedCommits([1, 2, 3], [4, 5], false, 4);
  assert.deepEqual(cappedByOverflow, { commits: [1, 2, 3, 4], capped: true, hasMore: false });
  const exactDone = appendCappedCommits([1, 2], [3, 4], false, 4);
  assert.deepEqual(exactDone, { commits: [1, 2, 3, 4], capped: false, hasMore: false });

  const makeItem = (worktreeId: string, isActive: boolean) => ({
    record: {
      worktreeId,
      repoId: worktreeId,
      path: `/tmp/${worktreeId}`,
      displayName: worktreeId,
      trusted: true,
      isFavorite: false,
      watchLive: false,
      lastCheckedAt: null,
      snapshot: null,
      updatedAt: 0,
    },
    isActive,
    watchDegraded: null,
  });
  assert.equal(resolveInitialRepoId([makeItem("cold", false), makeItem("focused", true)]), "focused");
  assert.equal(resolveInitialRepoId([makeItem("first", false), makeItem("second", false)]), "first");
  assert.equal(resolveInitialRepoId([]), null);
});

test("buildCompactFileTree compacts single-child folders, sorts folders before files, and handles flat/trailing-slash paths", () => {
  const paths = [
    "README.md",
    ".github/actions/upload_ide/action.yml",
    ".github/workflows/ide.yml",
    "build/src/org/jetbrains/intellij/build/RebasedProperties.kt",
    "docs/",
  ];
  const tree = buildCompactFileTree(paths, (p) => p);
  assert.equal(tree[0].kind, "folder");
  assert.equal(tree[0].name, ".github");
  if (tree[0].kind === "folder") {
    assert.equal(tree[0].fileCount, 2);
    assert.equal(tree[0].children[0].kind, "folder");
    assert.equal(tree[0].children[0].name, "actions/upload_ide");
    assert.equal(tree[0].children[1].name, "workflows");
  }
  assert.equal(tree[1].kind, "folder");
  assert.equal(tree[1].name, "build/src/org/jetbrains/intellij/build");
  assert.equal(tree[2].kind, "file");
  assert.equal(tree[2].name, "docs/");
  assert.equal(tree[3].kind, "file");
  assert.equal(tree[3].name, "README.md");

  const keys = collectFolderKeys(tree, "sec");
  assert.ok(keys.includes("sec:.github"));
  assert.ok(keys.includes("sec:.github/actions/upload_ide"));

  const collapsedRows = flattenFileTree(tree, { "sec:.github": true }, "sec");
  assert.equal(collapsedRows.some((r) => r.name === "actions/upload_ide"), false);
  assert.equal(collapsedRows.some((r) => r.name === "build/src/org/jetbrains/intellij/build"), true);

  const flat = buildCompactFileTree(["src/a.ts", "docs/"], (p) => p, { groupByFolder: false });
  assert.equal(flat.length, 2);
  assert.equal(flat[0].kind, "file");
  assert.equal(flat[0].name, "a.ts");
  assert.equal(flat[0].kind === "file" ? flat[0].parentFolder : "", "src");
  assert.equal(flat[1].name, "docs/");
});

test("overlayGuard records and expires recent overlay dismissals within windowMs", () => {
  markOverlayDismissed(1000);
  assert.equal(wasOverlayJustDismissed(1000, 60), true);
  assert.equal(wasOverlayJustDismissed(1055, 60), true);
  assert.equal(wasOverlayJustDismissed(1061, 60), false);
  assert.equal(wasOverlayJustDismissed(999, 60), false);
});
