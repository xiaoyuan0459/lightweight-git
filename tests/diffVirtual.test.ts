import assert from "node:assert/strict";
import test from "node:test";
import type { DiffHunk } from "../src/api/types.ts";
import { buildDiffVirtualRows, findDiffSearchMatches } from "../src/utils/diffVirtual.ts";

const sampleHunks: DiffHunk[] = [
  {
    id: "h1",
    header: "@@ -1,4 +1,5 @@",
    oldStart: 1,
    oldLines: 4,
    newStart: 1,
    newLines: 5,
    lines: [
      { kind: "context", oldLine: 1, newLine: 1, text: "const sharedToken = 1;" },
      { kind: "delete", oldLine: 2, newLine: null, text: "const oldVal = 'Alpha';" },
      { kind: "delete", oldLine: 3, newLine: null, text: "const removedOnly = true;" },
      { kind: "add", oldLine: null, newLine: 2, text: "const newVal = 'Beta';" },
      { kind: "context", oldLine: 4, newLine: 3, text: "export { sharedToken };" },
    ],
  },
  {
    id: "h2",
    header: "@@ -20,1 +20,2 @@",
    oldStart: 20,
    oldLines: 1,
    newStart: 20,
    newLines: 2,
    lines: [
      { kind: "add", oldLine: null, newLine: 20, text: "// second hunk sharedToken" },
    ],
  },
];

test("buildDiffVirtualRows flattens split, split+swapSides, and unified modes with paired intraline hints", () => {
  const split = buildDiffVirtualRows(sampleHunks, "split", false);
  // h1 header + 4 split rows (context, paired del+add, unpaired del, context) + h2 header + 1 split row = 7
  assert.equal(split.rows.length, 7);
  assert.deepEqual(split.hunkRowIndices, [0, 5]);
  assert.equal(split.rows[0].kind, "hunk");

  const r1 = split.rows[1];
  assert.equal(r1.kind, "split");
  assert.equal(r1.first, r1.second);
  assert.equal(r1.firstLn, 1);
  assert.equal(r1.secondLn, 1);

  const r2 = split.rows[2];
  assert.equal(r2.kind, "split");
  assert.equal(r2.first?.text, "const oldVal = 'Alpha';");
  assert.equal(r2.second?.text, "const newVal = 'Beta';");
  assert.equal(r2.pairedOld, r2.first);
  assert.equal(r2.pairedNew, r2.second);

  const r3 = split.rows[3];
  assert.equal(r3.kind, "split");
  assert.equal(r3.first?.text, "const removedOnly = true;");
  assert.equal(r3.second, null);
  assert.equal(r3.pairedOld, null);
  assert.equal(r3.pairedNew, null);

  const swapped = buildDiffVirtualRows(sampleHunks, "split", true);
  const sr2 = swapped.rows[2];
  assert.equal(sr2.kind, "split");
  assert.equal(sr2.first?.text, "const newVal = 'Beta';");
  assert.equal(sr2.firstSelectKind, "add");
  assert.equal(sr2.second?.text, "const oldVal = 'Alpha';");
  assert.equal(sr2.secondSelectKind, "delete");
  assert.equal(sr2.pairedOld?.text, "const oldVal = 'Alpha';");
  assert.equal(sr2.pairedNew?.text, "const newVal = 'Beta';");

  const unified = buildDiffVirtualRows(sampleHunks, "unified", false);
  // h1 + 5 lines + h2 + 1 line = 8
  assert.equal(unified.rows.length, 8);
  assert.deepEqual(unified.hunkRowIndices, [0, 6]);
  const uDel = unified.rows[2];
  const uAdd = unified.rows[4];
  assert.equal(uDel.kind, "unified");
  assert.equal(uAdd.kind, "unified");
  assert.equal(uDel.pairedOld?.text, "const oldVal = 'Alpha';");
  assert.equal(uDel.pairedNew?.text, "const newVal = 'Beta';");
  assert.equal(uAdd.pairedOld?.text, "const oldVal = 'Alpha';");
  assert.equal(uAdd.pairedNew?.text, "const newVal = 'Beta';");
  assert.equal(unified.rows[3].kind, "unified");
  assert.equal(unified.rows[3].pairedOld, null);
});

test("findDiffSearchMatches counts split context once and distinct split sides independently", () => {
  const splitRows = buildDiffVirtualRows(sampleHunks, "split", false).rows;

  // `sharedToken` appears in context line 1 (once, not twice), context line 4 (once), and h2 line (second side).
  const sharedHits = findDiffSearchMatches(splitRows, "SHAREDTOKEN");
  assert.deepEqual(sharedHits, [
    { rowIndex: 1, side: "first" },
    { rowIndex: 4, side: "first" },
    { rowIndex: 6, side: "second" },
  ]);

  // `Val` appears on both `first` (oldVal) and `second` (newVal) of row 2; both must be matched.
  const valHits = findDiffSearchMatches(splitRows, "Val");
  assert.deepEqual(valHits, [
    { rowIndex: 2, side: "first" },
    { rowIndex: 2, side: "second" },
  ]);

  const unifiedRows = buildDiffVirtualRows(sampleHunks, "unified", false).rows;
  assert.deepEqual(findDiffSearchMatches(unifiedRows, "val"), [
    { rowIndex: 2, side: "unified" },
    { rowIndex: 4, side: "unified" },
  ]);
  assert.deepEqual(findDiffSearchMatches(unifiedRows, "   "), []);
});
