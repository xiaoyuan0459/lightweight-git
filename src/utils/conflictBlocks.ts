export type ConflictChoice = "ours" | "theirs" | "both" | "base";

export interface ConflictBlock {
  index: number;
  startLine: number;
  baseLine: number | null;
  sepLine: number;
  endLine: number;
  from: number;
  to: number;
  oursText: string;
  baseText: string | null;
  theirsText: string;
  oursLineCount: number;
  baseLineCount: number | null;
  theirsLineCount: number;
  hasBase: boolean;
  eol: "\r\n" | "\n";
}

export interface ConflictEdit {
  from: number;
  to: number;
  insert: string;
}

interface ScannedLine {
  lineNo: number;
  start: number;
  end: number;
  nextStart: number;
  eol: "\r\n" | "\n";
  text: string;
}

const START_RE = /^<{7}(?: |$)/;
const BASE_RE = /^\|{7}(?: |$)/;
const SEP_RE = /^={7}$/;
const END_RE = /^>{7}(?: |$)/;
const STRAY_MARKER_RE = /^(?:<{7}(?: |$)|={7}$|>{7}(?: |$))/;

function scanLines(text: string): ScannedLine[] {
  const lines: ScannedLine[] = [];
  let pos = 0;
  let lineNo = 1;
  while (pos < text.length) {
    const nl = text.indexOf("\n", pos);
    if (nl === -1) {
      lines.push({
        lineNo,
        start: pos,
        end: text.length,
        nextStart: text.length,
        eol: "\n",
        text: text.slice(pos),
      });
      break;
    }
    const isCrlf = nl > pos && text[nl - 1] === "\r";
    const end = isCrlf ? nl - 1 : nl;
    lines.push({
      lineNo,
      start: pos,
      end,
      nextStart: nl + 1,
      eol: isCrlf ? "\r\n" : "\n",
      text: text.slice(pos, end),
    });
    pos = nl + 1;
    lineNo += 1;
  }
  return lines;
}

function sliceRegion(
  text: string,
  lines: ScannedLine[],
  afterMarkerIdx: number,
  beforeMarkerIdx: number,
): { text: string; lineCount: number } {
  const count = beforeMarkerIdx - afterMarkerIdx - 1;
  if (count <= 0) return { text: "", lineCount: 0 };
  const from = lines[afterMarkerIdx].nextStart;
  const to = lines[beforeMarkerIdx - 1].end;
  return { text: text.slice(from, to), lineCount: count };
}

/**
 * Parses Git 2-way (`<<<<<<<` / `=======` / `>>>>>>>`) and diff3
 * (`<<<<<<<` / `|||||||` / `=======` / `>>>>>>>`) conflict blocks from document text.
 */
export function parseConflictBlocks(text: string): ConflictBlock[] {
  if (!text) return [];
  const lines = scanLines(text);
  const blocks: ConflictBlock[] = [];

  let startIdx: number | null = null;
  let baseIdx: number | null = null;
  let sepIdx: number | null = null;

  for (let i = 0; i < lines.length; i += 1) {
    const lineText = lines[i].text;
    if (START_RE.test(lineText)) {
      startIdx = i;
      baseIdx = null;
      sepIdx = null;
      continue;
    }
    if (startIdx === null) continue;

    if (sepIdx === null && baseIdx === null && BASE_RE.test(lineText)) {
      baseIdx = i;
      continue;
    }
    if (sepIdx === null && SEP_RE.test(lineText)) {
      sepIdx = i;
      continue;
    }
    if (sepIdx !== null && END_RE.test(lineText)) {
      const start = lines[startIdx];
      const base = baseIdx !== null ? lines[baseIdx] : null;
      const sep = lines[sepIdx];
      const end = lines[i];

      const oursMidIdx = baseIdx !== null ? baseIdx : sepIdx;
      const ours = sliceRegion(text, lines, startIdx, oursMidIdx);
      const baseRegion = baseIdx !== null ? sliceRegion(text, lines, baseIdx, sepIdx) : null;
      const theirs = sliceRegion(text, lines, sepIdx, i);

      blocks.push({
        index: blocks.length,
        startLine: start.lineNo,
        baseLine: base ? base.lineNo : null,
        sepLine: sep.lineNo,
        endLine: end.lineNo,
        from: start.start,
        to: end.end,
        oursText: ours.text,
        baseText: baseRegion ? baseRegion.text : null,
        theirsText: theirs.text,
        oursLineCount: ours.lineCount,
        baseLineCount: baseRegion ? baseRegion.lineCount : null,
        theirsLineCount: theirs.lineCount,
        hasBase: base !== null,
        eol: start.eol,
      });

      startIdx = null;
      baseIdx = null;
      sepIdx = null;
    }
  }

  return blocks;
}

/** Returns true if any line looks like a Git conflict marker (complete or truncated). */
export function hasStrayConflictMarkers(text: string): boolean {
  if (!text) return false;
  for (const line of scanLines(text)) {
    if (STRAY_MARKER_RE.test(line.text)) return true;
  }
  return false;
}

/** Returns the index of the conflict block enclosing `cursorLine`, or -1 if none. */
export function findActiveConflictBlockIndex(blocks: readonly ConflictBlock[], cursorLine: number): number {
  for (let i = 0; i < blocks.length; i += 1) {
    const b = blocks[i];
    if (cursorLine >= b.startLine && cursorLine <= b.endLine) return i;
  }
  return -1;
}

/** Computes a minimal document edit resolving a single conflict block with EOL hygiene. */
export function computeBlockResolutionEdit(
  text: string,
  block: ConflictBlock,
  choice: ConflictChoice,
): ConflictEdit {
  let insert = "";
  let chosenLineCount = 0;

  if (choice === "ours") {
    insert = block.oursText;
    chosenLineCount = block.oursLineCount;
  } else if (choice === "theirs") {
    insert = block.theirsText;
    chosenLineCount = block.theirsLineCount;
  } else if (choice === "base") {
    insert = block.baseText ?? "";
    chosenLineCount = block.baseLineCount ?? 0;
  } else {
    chosenLineCount = block.oursLineCount + block.theirsLineCount;
    if (block.oursLineCount > 0 && block.theirsLineCount > 0) {
      insert = `${block.oursText}${block.eol}${block.theirsText}`;
    } else if (block.oursLineCount > 0) {
      insert = block.oursText;
    } else {
      insert = block.theirsText;
    }
  }

  let from = block.from;
  let to = block.to;

  // Only consume a bounding EOL when the resolved side genuinely contained 0 lines.
  // A side with >=1 intentional blank line already needs that bounding EOL preserved.
  if (chosenLineCount === 0 && insert === "") {
    if (text.slice(to, to + 2) === "\r\n") {
      to += 2;
    } else if (text[to] === "\n") {
      to += 1;
    } else if (from >= 2 && text.slice(from - 2, from) === "\r\n") {
      from -= 2;
    } else if (from >= 1 && text[from - 1] === "\n") {
      from -= 1;
    }
  }

  return { from, to, insert };
}

/** Pure helper returning updated text after resolving one conflict block by index. */
export function applyConflictBlockChoice(
  text: string,
  blockIndex: number,
  choice: ConflictChoice,
): string {
  const blocks = parseConflictBlocks(text);
  const block = blocks[blockIndex];
  if (!block) return text;
  const edit = computeBlockResolutionEdit(text, block, choice);
  return `${text.slice(0, edit.from)}${edit.insert}${text.slice(edit.to)}`;
}
