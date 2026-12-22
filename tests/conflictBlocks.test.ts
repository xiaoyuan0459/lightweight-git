import assert from "node:assert/strict";
import test from "node:test";
import {
  applyConflictBlockChoice,
  computeBlockResolutionEdit,
  findActiveConflictBlockIndex,
  hasStrayConflictMarkers,
  parseConflictBlocks,
} from "../src/utils/conflictBlocks.ts";

test("parseConflictBlocks parses standard 2-way LF conflicts and resolves ours/theirs/both", () => {
  const doc = [
    "line 1",
    "<<<<<<< HEAD",
    "ours a",
    "ours b",
    "=======",
    "theirs x",
    ">>>>>>> feature",
    "line 2",
  ].join("\n");

  const blocks = parseConflictBlocks(doc);
  assert.equal(blocks.length, 1);
  const b = blocks[0];
  assert.equal(b.index, 0);
  assert.equal(b.startLine, 2);
  assert.equal(b.baseLine, null);
  assert.equal(b.sepLine, 5);
  assert.equal(b.endLine, 7);
  assert.equal(b.hasBase, false);
  assert.equal(b.eol, "\n");
  assert.equal(b.oursText, "ours a\nours b");
  assert.equal(b.baseText, null);
  assert.equal(b.theirsText, "theirs x");

  assert.equal(
    applyConflictBlockChoice(doc, 0, "ours"),
    "line 1\nours a\nours b\nline 2",
  );
  assert.equal(
    applyConflictBlockChoice(doc, 0, "theirs"),
    "line 1\ntheirs x\nline 2",
  );
  assert.equal(
    applyConflictBlockChoice(doc, 0, "both"),
    "line 1\nours a\nours b\ntheirs x\nline 2",
  );
});

test("parseConflictBlocks preserves CRLF endings and resolves diff3 base sections", () => {
  const doc = [
    "header",
    "<<<<<<< ours",
    "const x = 2;",
    "||||||| merged common ancestors",
    "const x = 1;",
    "=======",
    "const x = 3;",
    ">>>>>>> theirs",
    "footer",
  ].join("\r\n");

  const blocks = parseConflictBlocks(doc);
  assert.equal(blocks.length, 1);
  assert.equal(blocks[0].hasBase, true);
  assert.equal(blocks[0].baseLine, 4);
  assert.equal(blocks[0].eol, "\r\n");
  assert.equal(blocks[0].baseText, "const x = 1;");

  assert.equal(
    applyConflictBlockChoice(doc, 0, "base"),
    "header\r\nconst x = 1;\r\nfooter",
  );
  assert.equal(
    applyConflictBlockChoice(doc, 0, "both"),
    "header\r\nconst x = 2;\r\nconst x = 3;\r\nfooter",
  );
});

test("resolve handles multiple blocks, BOF/EOF without trailing newline, and empty-side newline cleanup", () => {
  const multi = [
    "<<<<<<< HEAD",
    "first-ours",
    "=======",
    "first-theirs",
    ">>>>>>> side",
    "middle",
    "<<<<<<< HEAD",
    "=======",
    "added-at-eof",
    ">>>>>>> side",
  ].join("\n");

  const blocks = parseConflictBlocks(multi);
  assert.equal(blocks.length, 2);
  assert.equal(blocks[0].startLine, 1);
  assert.equal(blocks[1].startLine, 7);
  assert.equal(blocks[1].oursLineCount, 0);

  // Choosing empty `ours` on the second block at EOF removes the trailing separator newline cleanly.
  const afterSecondOurs = applyConflictBlockChoice(multi, 1, "ours");
  assert.equal(
    afterSecondOurs,
    ["<<<<<<< HEAD", "first-ours", "=======", "first-theirs", ">>>>>>> side", "middle"].join("\n"),
  );

  // Empty side in the middle of CRLF document removes trailing CRLF so no blank line remains.
  const midEmpty = "a\r\n<<<<<<< HEAD\r\n=======\r\nadded\r\n>>>>>>> side\r\nb\r\n";
  const edit = computeBlockResolutionEdit(midEmpty, parseConflictBlocks(midEmpty)[0], "ours");
  assert.equal(
    `${midEmpty.slice(0, edit.from)}${edit.insert}${midEmpty.slice(edit.to)}`,
    "a\r\nb\r\n",
  );

  // Intentional single blank line on `ours` is preserved when choosing `ours`.
  const singleBlankOurs = "a\n<<<<<<< HEAD\n\n=======\n>>>>>>> side\nb\n";
  assert.equal(applyConflictBlockChoice(singleBlankOurs, 0, "ours"), "a\n\nb\n");
  assert.equal(applyConflictBlockChoice(singleBlankOurs, 0, "theirs"), "a\nb\n");

  // Single empty-side conflict spanning whole file collapses to empty string.
  const wholeEmpty = "<<<<<<< HEAD\n=======\nadded\n>>>>>>> side";
  assert.equal(applyConflictBlockChoice(wholeEmpty, 0, "ours"), "");
});

test("hasStrayConflictMarkers detects complete blocks, partial markers, and stays clean otherwise", () => {
  assert.equal(hasStrayConflictMarkers(""), false);
  assert.equal(hasStrayConflictMarkers("plain code\n<<<<<<<not-a-marker-without-space"), false);
  assert.equal(hasStrayConflictMarkers("<<<<<<< HEAD\nfoo\n=======\nbar\n>>>>>>> b"), true);
  assert.equal(hasStrayConflictMarkers("=======\n"), true);
  assert.equal(hasStrayConflictMarkers("broken\n>>>>>>> branch"), true);
});

test("findActiveConflictBlockIndex matches enclosing line ranges and restarts on nested start markers", () => {
  const doc = [
    "<<<<<<< malformed",
    "stale",
    "<<<<<<< real-start",
    "ours",
    "=======",
    "theirs",
    ">>>>>>> real-end",
    "after",
    "<<<<<<< two",
    "o2",
    "=======",
    "t2",
    ">>>>>>> e2",
  ].join("\n");

  const blocks = parseConflictBlocks(doc);
  assert.equal(blocks.length, 2);
  assert.equal(blocks[0].startLine, 3);
  assert.equal(blocks[0].endLine, 7);
  assert.equal(blocks[0].oursText, "ours");
  assert.equal(findActiveConflictBlockIndex(blocks, 1), -1);
  assert.equal(findActiveConflictBlockIndex(blocks, 3), 0);
  assert.equal(findActiveConflictBlockIndex(blocks, 5), 0);
  assert.equal(findActiveConflictBlockIndex(blocks, 8), -1);
  assert.equal(findActiveConflictBlockIndex(blocks, 10), 1);
  assert.equal(findActiveConflictBlockIndex(blocks, 13), 1);
});
