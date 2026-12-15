const TRAILER_RE = /^[A-Za-z][A-Za-z0-9-]*:\s+.+$/;
const BULLET_RE = /^(\s*(?:[-*+]|\d+[.)])\s+)(.+)$/;

function wrapParagraph(text: string, width = 72, firstPrefix = "", subsequentIndent = ""): string[] {
  const words = text.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  const lines: string[] = [];
  let cur = firstPrefix + words[0];
  for (let i = 1; i < words.length; i += 1) {
    const w = words[i];
    if (cur.length + 1 + w.length <= width) {
      cur += ` ${w}`;
    } else {
      lines.push(cur);
      cur = subsequentIndent + w;
    }
  }
  lines.push(cur);
  return lines;
}

/**
 * Normalizes line endings, inserts a blank separator line after the subject,
 * and wraps body paragraphs at 72 characters while preserving code fences, nested bullets, and trailing Git trailers.
 */
export function reformatCommitMessage(raw: string): string {
  const lines = raw
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((l) => l.replace(/[ \t]+$/g, ""));

  let idx = 0;
  while (idx < lines.length && lines[idx].trim() === "") idx += 1;
  if (idx >= lines.length) return "";

  const subject = lines[idx].trim();
  idx += 1;
  while (idx < lines.length && lines[idx].trim() === "") idx += 1;
  if (idx >= lines.length) return subject;

  let end = lines.length - 1;
  while (end >= idx && lines[end].trim() === "") end -= 1;

  // Detect trailing Git trailer block strictly at the end of the message.
  let trailerStart = end + 1;
  let scan = end;
  while (scan >= idx && TRAILER_RE.test(lines[scan].trim())) scan -= 1;
  if (scan < end && (scan < idx || lines[scan].trim() === "")) {
    trailerStart = scan + 1;
  }

  const out: string[] = [subject, ""];
  let inFence = false;
  let paragraphBuf: string[] = [];

  const flushParagraph = () => {
    if (paragraphBuf.length === 0) return;
    out.push(...wrapParagraph(paragraphBuf.join(" "), 72));
    paragraphBuf = [];
  };

  for (let i = idx; i <= end; i += 1) {
    const line = lines[i];
    const trimmed = line.trim();

    if (i >= trailerStart) {
      flushParagraph();
      out.push(trimmed);
      continue;
    }
    if (trimmed.startsWith("```")) {
      flushParagraph();
      inFence = !inFence;
      out.push(line);
      continue;
    }
    if (inFence) {
      flushParagraph();
      out.push(line);
      continue;
    }
    if (trimmed === "") {
      flushParagraph();
      if (out[out.length - 1] !== "") out.push("");
      continue;
    }
    const bulletMatch = line.match(BULLET_RE);
    if (bulletMatch) {
      flushParagraph();
      const prefix = bulletMatch[1];
      out.push(...wrapParagraph(bulletMatch[2], 72, prefix, " ".repeat(prefix.length)));
      continue;
    }
    if (line.startsWith("  ") || line.startsWith("\t")) {
      flushParagraph();
      out.push(line);
      continue;
    }
    paragraphBuf.push(trimmed);
  }
  flushParagraph();

  while (out.length > 0 && out[out.length - 1] === "") out.pop();
  return out.join("\n");
}
