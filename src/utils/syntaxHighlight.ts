export interface SyntaxToken {
  text: string;
  cls: "syn-kw" | "syn-str" | "syn-num" | "syn-cmt" | "syn-type" | "syn-fn" | null;
}

interface LangProfile {
  readonly keywords: ReadonlySet<string>;
  readonly lineComment: "//" | "#" | null;
  readonly blockComments: boolean;
  readonly htmlComments: boolean;
  readonly backtickString: boolean;
  readonly singleQuoteString: boolean;
  readonly rustLifetimes: boolean;
}

const JS_KW = new Set([
  "as", "async", "await", "break", "case", "catch", "class", "const", "continue", "debugger",
  "default", "delete", "do", "else", "enum", "export", "extends", "false", "finally", "for",
  "from", "function", "if", "implements", "import", "in", "instanceof", "interface", "let",
  "new", "null", "of", "package", "private", "protected", "public", "readonly", "return",
  "static", "super", "switch", "this", "throw", "true", "try", "type", "typeof", "undefined",
  "var", "void", "while", "with", "yield",
]);
const RUST_KW = new Set([
  "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
  "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
  "mut", "pub", "ref", "return", "Self", "self", "static", "struct", "super", "trait", "true",
  "type", "unsafe", "use", "where", "while",
]);
const PY_KW = new Set([
  "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
  "else", "except", "False", "finally", "for", "from", "global", "if", "import", "in", "is",
  "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return", "True", "try", "while",
  "with", "yield",
]);
const JVM_C_KW = new Set([
  "abstract", "bool", "boolean", "break", "byte", "case", "catch", "char", "class", "const",
  "continue", "data", "default", "defer", "do", "double", "else", "enum", "extends", "false",
  "final", "finally", "float", "for", "fun", "func", "go", "if", "implements", "import", "in",
  "int", "interface", "internal", "is", "long", "map", "namespace", "new", "null", "object",
  "override", "package", "private", "protected", "public", "return", "sealed", "short", "static",
  "struct", "super", "suspend", "switch", "this", "throw", "true", "try", "type", "val", "var",
  "void", "when", "while",
]);
const SH_KW = new Set([
  "case", "do", "done", "elif", "else", "esac", "export", "fi", "for", "function", "if", "in",
  "local", "readonly", "return", "select", "then", "until", "while", "true", "false",
]);
const JSON_KW = new Set(["true", "false", "null"]);
const CSS_KW = new Set(["important", "var", "calc"]);
const EMPTY_KW = new Set<string>();

const P_RUST: LangProfile = { keywords: RUST_KW, lineComment: "//", blockComments: true, htmlComments: false, backtickString: false, singleQuoteString: true, rustLifetimes: true };
const P_JS: LangProfile = { keywords: JS_KW, lineComment: "//", blockComments: true, htmlComments: false, backtickString: true, singleQuoteString: true, rustLifetimes: false };
const P_VUE: LangProfile = { ...P_JS, htmlComments: true };
const P_JSON: LangProfile = { keywords: JSON_KW, lineComment: null, blockComments: false, htmlComments: false, backtickString: false, singleQuoteString: false, rustLifetimes: false };
const P_PY: LangProfile = { keywords: PY_KW, lineComment: "#", blockComments: false, htmlComments: false, backtickString: false, singleQuoteString: true, rustLifetimes: false };
const P_CLIK: LangProfile = { keywords: JVM_C_KW, lineComment: "//", blockComments: true, htmlComments: false, backtickString: false, singleQuoteString: true, rustLifetimes: false };
const P_GO: LangProfile = { ...P_CLIK, backtickString: true };
const P_SH: LangProfile = { keywords: SH_KW, lineComment: "#", blockComments: false, htmlComments: false, backtickString: true, singleQuoteString: true, rustLifetimes: false };
const P_TOML: LangProfile = { ...P_SH, backtickString: false };
const P_CSS: LangProfile = { keywords: CSS_KW, lineComment: "//", blockComments: true, htmlComments: false, backtickString: false, singleQuoteString: true, rustLifetimes: false };
const P_HTML: LangProfile = { keywords: EMPTY_KW, lineComment: null, blockComments: false, htmlComments: true, backtickString: false, singleQuoteString: false, rustLifetimes: false };
const P_MD: LangProfile = { keywords: EMPTY_KW, lineComment: null, blockComments: false, htmlComments: true, backtickString: true, singleQuoteString: false, rustLifetimes: false };

const EXT_PROFILE: Record<string, LangProfile> = {
  rs: P_RUST, ts: P_JS, tsx: P_JS, mts: P_JS, cts: P_JS, js: P_JS, jsx: P_JS, mjs: P_JS, cjs: P_JS,
  vue: P_VUE, json: P_JSON, py: P_PY, go: P_GO,
  java: P_CLIK, kt: P_CLIK, kts: P_CLIK, c: P_CLIK, h: P_CLIK, cpp: P_CLIK, hpp: P_CLIK, cs: P_CLIK,
  sh: P_SH, bash: P_SH, zsh: P_SH, ps1: P_SH, yaml: P_SH, yml: P_SH, toml: P_TOML,
  css: P_CSS, scss: P_CSS, less: P_CSS, html: P_HTML, xml: P_HTML, svg: P_HTML, md: P_MD,
};

function profileForPath(filePath: string): LangProfile | null {
  const dot = filePath.lastIndexOf(".");
  if (dot < 0) return null;
  return EXT_PROFILE[filePath.slice(dot + 1).toLowerCase()] ?? null;
}

const isAlpha = (c: number) => (c >= 97 && c <= 122) || (c >= 65 && c <= 90);
const isDigit = (c: number) => c >= 48 && c <= 57;
const isIdentStart = (c: number) => isAlpha(c) || c === 95 || c === 36;
const isIdentChar = (c: number) => isIdentStart(c) || isDigit(c);
const isHex = (c: number) => isDigit(c) || (c >= 97 && c <= 102) || (c >= 65 && c <= 70);

function hasLowercase(s: string): boolean {
  for (let i = 1; i < s.length; i += 1) {
    const c = s.charCodeAt(i);
    if (c >= 97 && c <= 122) return true;
  }
  return false;
}

function pushToken(out: SyntaxToken[], text: string, cls: SyntaxToken["cls"]) {
  if (!text) return;
  const last = out[out.length - 1];
  if (last && last.cls === cls) last.text += text;
  else out.push({ text, cls });
}

export function tokenizeLine(line: string, filePath: string): SyntaxToken[] {
  if (!line || line.length > 800) return [{ text: line, cls: null }];
  const prof = profileForPath(filePath);
  if (!prof) return [{ text: line, cls: null }];

  const tokens: SyntaxToken[] = [];
  const n = line.length;
  let i = 0;

  while (i < n) {
    const c = line.charCodeAt(i);

    if (c === 47 && i + 1 < n) {
      const next = line.charCodeAt(i + 1);
      if (prof.lineComment === "//" && next === 47) {
        pushToken(tokens, line.slice(i), "syn-cmt");
        break;
      }
      if (prof.blockComments && next === 42) {
        const endIdx = line.indexOf("*/", i + 2);
        const stop = endIdx >= 0 ? endIdx + 2 : n;
        pushToken(tokens, line.slice(i, stop), "syn-cmt");
        i = stop;
        continue;
      }
    }
    if (prof.lineComment === "#" && c === 35) {
      pushToken(tokens, line.slice(i), "syn-cmt");
      break;
    }
    if (prof.htmlComments && c === 60 && line.startsWith("<!--", i)) {
      const endIdx = line.indexOf("-->", i + 4);
      const stop = endIdx >= 0 ? endIdx + 3 : n;
      pushToken(tokens, line.slice(i, stop), "syn-cmt");
      i = stop;
      continue;
    }

    // Rust lifetime `'a`, `'static`, `'_` vs char literal `'x'` / `'\n'`
    if (prof.rustLifetimes && c === 39 && i + 1 < n) {
      const n1 = line.charCodeAt(i + 1);
      if (isIdentStart(n1)) {
        let j = i + 2;
        while (j < n && isIdentChar(line.charCodeAt(j))) j += 1;
        if (j >= n || line.charCodeAt(j) !== 39) {
          pushToken(tokens, line.slice(i, j), "syn-type");
          i = j;
          continue;
        }
      }
    }

    if (c === 34 || (prof.singleQuoteString && c === 39) || (prof.backtickString && c === 96)) {
      let j = i + 1;
      while (j < n) {
        const cj = line.charCodeAt(j);
        if (cj === 92) {
          j += 2;
          continue;
        }
        j += 1;
        if (cj === c) break;
      }
      pushToken(tokens, line.slice(i, Math.min(j, n)), "syn-str");
      i = Math.min(j, n);
      continue;
    }

    if (isDigit(c) && (i === 0 || !isIdentChar(line.charCodeAt(i - 1)))) {
      let j = i + 1;
      const radix = c === 48 && j < n ? line.charCodeAt(j) : 0;
      if (radix === 120 || radix === 88) {
        j += 1;
        while (j < n && (isHex(line.charCodeAt(j)) || line.charCodeAt(j) === 95)) j += 1;
      } else if (radix === 98 || radix === 66 || radix === 111 || radix === 79) {
        j += 1;
        while (j < n && (isDigit(line.charCodeAt(j)) || line.charCodeAt(j) === 95)) j += 1;
      } else {
        let sawDot = false;
        while (j < n) {
          const cj = line.charCodeAt(j);
          if (isDigit(cj) || cj === 95) {
            j += 1;
          } else if (cj === 46 && !sawDot && j + 1 < n && isDigit(line.charCodeAt(j + 1))) {
            sawDot = true;
            j += 1;
          } else if ((cj === 101 || cj === 69) && j + 1 < n) {
            const k = line.charCodeAt(j + 1) === 43 || line.charCodeAt(j + 1) === 45 ? j + 2 : j + 1;
            if (k < n && isDigit(line.charCodeAt(k))) {
              j = k + 1;
            } else {
              break;
            }
          } else {
            break;
          }
        }
      }
      pushToken(tokens, line.slice(i, j), "syn-num");
      i = j;
      continue;
    }

    if (isIdentStart(c)) {
      let j = i + 1;
      while (j < n && isIdentChar(line.charCodeAt(j))) j += 1;
      const word = line.slice(i, j);
      if (prof.keywords.has(word)) {
        pushToken(tokens, word, "syn-kw");
      } else if (c >= 65 && c <= 90 && hasLowercase(word)) {
        pushToken(tokens, word, "syn-type");
      } else if (j < n && line.charCodeAt(j) === 40) {
        pushToken(tokens, word, "syn-fn");
      } else {
        pushToken(tokens, word, null);
      }
      i = j;
      continue;
    }

    const start = i;
    i += 1;
    while (i < n) {
      const ck = line.charCodeAt(i);
      if (
        isIdentStart(ck) || isDigit(ck) || ck === 34 || ck === 39 || ck === 96 ||
        ck === 47 || ck === 35 || ck === 60
      ) break;
      i += 1;
    }
    pushToken(tokens, line.slice(start, i), null);
  }

  return tokens;
}
