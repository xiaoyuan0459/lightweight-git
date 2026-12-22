import type { DiffHunk, DiffLine } from "../api/types";

export interface DiffVirtualHunkRow {
  kind: "hunk";
  key: string;
  hunk: DiffHunk;
  hunkIdx: number;
}

export interface DiffVirtualSplitRow {
  kind: "split";
  key: string;
  hunk: DiffHunk;
  hunkIdx: number;
  rowIdx: number;
  first: DiffLine | null;
  firstIdx: number | null;
  firstLn: number | null;
  firstSelectKind: "delete" | "add";
  second: DiffLine | null;
  secondIdx: number | null;
  secondLn: number | null;
  secondSelectKind: "delete" | "add";
  pairedOld: DiffLine | null;
  pairedNew: DiffLine | null;
}

export interface DiffVirtualUnifiedRow {
  kind: "unified";
  key: string;
  hunk: DiffHunk;
  hunkIdx: number;
  lineIdx: number;
  line: DiffLine;
  pairedOld: DiffLine | null;
  pairedNew: DiffLine | null;
}

export type DiffVirtualRow = DiffVirtualHunkRow | DiffVirtualSplitRow | DiffVirtualUnifiedRow;

export interface DiffSearchHit {
  rowIndex: number;
  side: "first" | "second" | "unified";
}

interface LinePairRef {
  pairedOld: DiffLine | null;
  pairedNew: DiffLine | null;
}

/**
 * Flattens diff hunks into virtualizer rows without eagerly computing syntax
 * tokens or intraline diffs; those are computed lazily only for visible rows.
 */
export function buildDiffVirtualRows(
  hunks: readonly DiffHunk[],
  viewMode: "split" | "unified",
  swapSides: boolean,
): { rows: DiffVirtualRow[]; hunkRowIndices: number[] } {
  const rows: DiffVirtualRow[] = [];
  const hunkRowIndices: number[] = [];

  for (let hunkIdx = 0; hunkIdx < hunks.length; hunkIdx += 1) {
    const hunk = hunks[hunkIdx];
    hunkRowIndices.push(rows.length);
    rows.push({
      kind: "hunk",
      key: `h:${viewMode}:${swapSides ? 1 : 0}:${hunkIdx}:${hunk.id}`,
      hunk,
      hunkIdx,
    });

    const dels: Array<{ line: DiffLine; idx: number }> = [];
    const adds: Array<{ line: DiffLine; idx: number }> = [];
    const unifiedPairs: Array<LinePairRef | undefined> =
      viewMode === "unified" ? new Array(hunk.lines.length) : [];
    let splitRowIdx = 0;

    const flush = () => {
      const max = Math.max(dels.length, adds.length);
      for (let i = 0; i < max; i += 1) {
        const d = dels[i];
        const a = adds[i];
        const pairedOld = d && a ? d.line : null;
        const pairedNew = d && a ? a.line : null;
        if (viewMode === "unified") {
          const ref: LinePairRef = { pairedOld, pairedNew };
          if (d) unifiedPairs[d.idx] = ref;
          if (a) unifiedPairs[a.idx] = ref;
        } else {
          rows.push(
            swapSides
              ? {
                  kind: "split",
                  key: `s:1:${hunkIdx}:${splitRowIdx}`,
                  hunk,
                  hunkIdx,
                  rowIdx: splitRowIdx,
                  first: a?.line ?? null,
                  firstIdx: a?.idx ?? null,
                  firstLn: a?.line.newLine ?? null,
                  firstSelectKind: "add",
                  second: d?.line ?? null,
                  secondIdx: d?.idx ?? null,
                  secondLn: d?.line.oldLine ?? null,
                  secondSelectKind: "delete",
                  pairedOld,
                  pairedNew,
                }
              : {
                  kind: "split",
                  key: `s:0:${hunkIdx}:${splitRowIdx}`,
                  hunk,
                  hunkIdx,
                  rowIdx: splitRowIdx,
                  first: d?.line ?? null,
                  firstIdx: d?.idx ?? null,
                  firstLn: d?.line.oldLine ?? null,
                  firstSelectKind: "delete",
                  second: a?.line ?? null,
                  secondIdx: a?.idx ?? null,
                  secondLn: a?.line.newLine ?? null,
                  secondSelectKind: "add",
                  pairedOld,
                  pairedNew,
                },
          );
          splitRowIdx += 1;
        }
      }
      dels.length = 0;
      adds.length = 0;
    };

    for (let idx = 0; idx < hunk.lines.length; idx += 1) {
      const line = hunk.lines[idx];
      if (line.kind === "delete") {
        dels.push({ line, idx });
      } else if (line.kind === "add") {
        adds.push({ line, idx });
      } else {
        flush();
        if (viewMode === "split") {
          rows.push(
            swapSides
              ? {
                  kind: "split",
                  key: `s:1:${hunkIdx}:${splitRowIdx}`,
                  hunk,
                  hunkIdx,
                  rowIdx: splitRowIdx,
                  first: line,
                  firstIdx: idx,
                  firstLn: line.newLine,
                  firstSelectKind: "add",
                  second: line,
                  secondIdx: idx,
                  secondLn: line.oldLine,
                  secondSelectKind: "delete",
                  pairedOld: null,
                  pairedNew: null,
                }
              : {
                  kind: "split",
                  key: `s:0:${hunkIdx}:${splitRowIdx}`,
                  hunk,
                  hunkIdx,
                  rowIdx: splitRowIdx,
                  first: line,
                  firstIdx: idx,
                  firstLn: line.oldLine,
                  firstSelectKind: "delete",
                  second: line,
                  secondIdx: idx,
                  secondLn: line.newLine,
                  secondSelectKind: "add",
                  pairedOld: null,
                  pairedNew: null,
                },
          );
          splitRowIdx += 1;
        }
      }
    }
    flush();

    if (viewMode === "unified") {
      for (let lineIdx = 0; lineIdx < hunk.lines.length; lineIdx += 1) {
        const pair = unifiedPairs[lineIdx];
        rows.push({
          kind: "unified",
          key: `u:${hunkIdx}:${lineIdx}`,
          hunk,
          hunkIdx,
          lineIdx,
          line: hunk.lines[lineIdx],
          pairedOld: pair?.pairedOld ?? null,
          pairedNew: pair?.pairedNew ?? null,
        });
      }
    }
  }

  return { rows, hunkRowIndices };
}

/** Searches flattened diff rows without counting identical split context twice. */
export function findDiffSearchMatches(
  rows: readonly DiffVirtualRow[],
  query: string,
): DiffSearchHit[] {
  const q = query.trim().toLowerCase();
  if (!q) return [];
  const hits: DiffSearchHit[] = [];

  for (let rowIndex = 0; rowIndex < rows.length; rowIndex += 1) {
    const row = rows[rowIndex];
    if (row.kind === "split") {
      if (row.first && row.first.text.toLowerCase().includes(q)) {
        hits.push({ rowIndex, side: "first" });
      }
      if (row.second && row.second !== row.first && row.second.text.toLowerCase().includes(q)) {
        hits.push({ rowIndex, side: "second" });
      }
    } else if (row.kind === "unified") {
      if (row.line.text.toLowerCase().includes(q)) {
        hits.push({ rowIndex, side: "unified" });
      }
    }
  }

  return hits;
}
