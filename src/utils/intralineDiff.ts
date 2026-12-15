export interface HighlightRange {
  start: number;
  end: number;
}

export interface IntralineDiff {
  oldRanges: HighlightRange[];
  newRanges: HighlightRange[];
}

export interface StyledSegment {
  text: string;
  cls: string | null;
}

const MAX_INTRALINE_LEN = 600;
const MAX_INTRALINE_TOKENS = 120;
const DP_BUF = new Uint16Array((MAX_INTRALINE_TOKENS + 1) * (MAX_INTRALINE_TOKENS + 1));

interface Atom {
  text: string;
  start: number;
  end: number;
}

const isHighSurrogate = (c: number) => c >= 0xd800 && c <= 0xdbff;
const isLowSurrogate = (c: number) => c >= 0xdc00 && c <= 0xdfff;
const isWordCode = (c: number) =>
  (c >= 48 && c <= 57) || (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || c === 95;
const isSpaceCode = (c: number) => c === 32 || c === 9 || c === 10 || c === 13;

function tokenizeAtoms(str: string, baseOffset: number): Atom[] {
  const atoms: Atom[] = [];
  const n = str.length;
  let i = 0;
  while (i < n) {
    const c = str.charCodeAt(i);
    let j = i + 1;
    if (isWordCode(c)) {
      while (j < n && isWordCode(str.charCodeAt(j))) j += 1;
    } else if (isSpaceCode(c)) {
      while (j < n && isSpaceCode(str.charCodeAt(j))) j += 1;
    } else if (isHighSurrogate(c) && j < n && isLowSurrogate(str.charCodeAt(j))) {
      j += 1;
    }
    atoms.push({ text: str.slice(i, j), start: baseOffset + i, end: baseOffset + j });
    i = j;
  }
  return atoms;
}

function mergeRanges(ranges: HighlightRange[]): HighlightRange[] {
  if (ranges.length <= 1) return ranges;
  const merged: HighlightRange[] = [{ ...ranges[0] }];
  for (let i = 1; i < ranges.length; i += 1) {
    const prev = merged[merged.length - 1];
    const cur = ranges[i];
    if (cur.start <= prev.end) prev.end = Math.max(prev.end, cur.end);
    else merged.push({ ...cur });
  }
  return merged;
}

/**
 * Computes character highlight ranges for a paired deleted/added line.
 * Preserves UTF-16 surrogate pairs and uses a zero-allocation DP buffer.
 */
export function computeIntralineDiff(oldText: string, newText: string): IntralineDiff {
  if (!oldText || !newText || oldText === newText) {
    return { oldRanges: [], newRanges: [] };
  }

  let prefix = 0;
  const minLen = Math.min(oldText.length, newText.length);
  while (prefix < minLen && oldText.charCodeAt(prefix) === newText.charCodeAt(prefix)) {
    prefix += 1;
  }
  if (prefix > 0 && isHighSurrogate(oldText.charCodeAt(prefix - 1))) {
    prefix -= 1;
  }

  let suffix = 0;
  while (
    suffix < minLen - prefix &&
    oldText.charCodeAt(oldText.length - 1 - suffix) === newText.charCodeAt(newText.length - 1 - suffix)
  ) {
    suffix += 1;
  }
  if (suffix > 0 && isLowSurrogate(oldText.charCodeAt(oldText.length - suffix))) {
    suffix -= 1;
  }

  const oldMidEnd = oldText.length - suffix;
  const newMidEnd = newText.length - suffix;
  if (oldMidEnd - prefix > MAX_INTRALINE_LEN || newMidEnd - prefix > MAX_INTRALINE_LEN) {
    return { oldRanges: [], newRanges: [] };
  }

  const oldMid = oldText.slice(prefix, oldMidEnd);
  const newMid = newText.slice(prefix, newMidEnd);
  if (!oldMid && !newMid) return { oldRanges: [], newRanges: [] };
  if (!oldMid) return { oldRanges: [], newRanges: [{ start: prefix, end: newMidEnd }] };
  if (!newMid) return { oldRanges: [{ start: prefix, end: oldMidEnd }], newRanges: [] };

  const a = tokenizeAtoms(oldMid, prefix);
  const b = tokenizeAtoms(newMid, prefix);
  if (a.length > MAX_INTRALINE_TOKENS || b.length > MAX_INTRALINE_TOKENS) {
    return {
      oldRanges: [{ start: prefix, end: oldMidEnd }],
      newRanges: [{ start: prefix, end: newMidEnd }],
    };
  }

  const n = a.length;
  const m = b.length;
  const cols = m + 1;
  DP_BUF.fill(0, 0, (n + 1) * cols);
  for (let i = n - 1; i >= 0; i -= 1) {
    const rowOff = i * cols;
    const nextOff = rowOff + cols;
    const ai = a[i].text;
    for (let j = m - 1; j >= 0; j -= 1) {
      if (ai === b[j].text) {
        DP_BUF[rowOff + j] = DP_BUF[nextOff + j + 1] + 1;
      } else {
        const down = DP_BUF[nextOff + j];
        const right = DP_BUF[rowOff + j + 1];
        DP_BUF[rowOff + j] = down >= right ? down : right;
      }
    }
  }

  const oldRaw: HighlightRange[] = [];
  const newRaw: HighlightRange[] = [];
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (a[i].text === b[j].text) {
      i += 1;
      j += 1;
    } else if (DP_BUF[(i + 1) * cols + j] >= DP_BUF[i * cols + j + 1]) {
      oldRaw.push({ start: a[i].start, end: a[i].end });
      i += 1;
    } else {
      newRaw.push({ start: b[j].start, end: b[j].end });
      j += 1;
    }
  }
  while (i < n) {
    oldRaw.push({ start: a[i].start, end: a[i].end });
    i += 1;
  }
  while (j < m) {
    newRaw.push({ start: b[j].start, end: b[j].end });
    j += 1;
  }

  return { oldRanges: mergeRanges(oldRaw), newRanges: mergeRanges(newRaw) };
}

export function applyHighlightRanges(
  segments: StyledSegment[],
  ranges: HighlightRange[],
  highlightCls: string,
): StyledSegment[] {
  if (ranges.length === 0 || segments.length === 0) return segments;
  const out: StyledSegment[] = [];
  let pos = 0;
  let rIdx = 0;

  for (const seg of segments) {
    const segStart = pos;
    const segEnd = pos + seg.text.length;
    let cursor = segStart;
    while (rIdx < ranges.length && ranges[rIdx].end <= segStart) rIdx += 1;

    let k = rIdx;
    while (k < ranges.length && ranges[k].start < segEnd) {
      const r = ranges[k];
      if (r.start > cursor) {
        out.push({ text: seg.text.slice(cursor - segStart, r.start - segStart), cls: seg.cls });
        cursor = r.start;
      }
      const overlapEnd = Math.min(r.end, segEnd);
      if (overlapEnd > cursor) {
        out.push({
          text: seg.text.slice(cursor - segStart, overlapEnd - segStart),
          cls: seg.cls ? `${seg.cls} ${highlightCls}` : highlightCls,
        });
        cursor = overlapEnd;
      }
      if (r.end <= segEnd) k += 1;
      else break;
    }
    if (cursor < segEnd) {
      out.push({ text: seg.text.slice(cursor - segStart), cls: seg.cls });
    }
    pos = segEnd;
  }
  return out;
}
