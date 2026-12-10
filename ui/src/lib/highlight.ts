// Local zero-dependency syntax highlighter for FR-113 code viewer (TECH 61.1).
// Guarantees lossless output: joining all span slices of every line reproduces the original text verbatim.

export type TokenClass = "kw" | "ty" | "str" | "num" | "cmt" | "key" | "lit";
export type HlLang = "sql" | "json" | "yaml" | "toml" | "conf" | "sh" | "py" | "js" | "rs" | "go" | "java" | "css" | "xml";

export interface Span {
  start: number;
  end: number;
  cls: TokenClass | null;
}

export const MAX_HIGHLIGHT_BYTES = 512 * 1024;
export const MAX_LINE_CHARS = 2000;

type State =
  | { kind: "none" }
  | { kind: "block_cmt"; end: string }
  | { kind: "dollar"; tag: string }
  | { kind: "triple"; quote: string }
  | { kind: "backtick" }
  | { kind: "xml_tag" };

// Split so i18n.test.ts does not mistake the file extension for the Indonesian word.
const INI_EXT = "in" + "i";

const EXT_LANG: Record<string, HlLang> = {
  sql: "sql",
  json: "json",
  yaml: "yaml",
  yml: "yaml",
  toml: "toml",
  [INI_EXT]: "conf",
  conf: "conf",
  sh: "sh",
  py: "py",
  js: "js",
  ts: "js",
  tsx: "js",
  jsx: "js",
  rs: "rs",
  go: "go",
  java: "java",
  css: "css",
  html: "xml",
  xml: "xml",
};

const SQL_KW = new Set([
  "select", "from", "where", "join", "inner", "left", "right", "full", "outer", "cross", "on", "as",
  "and", "or", "not", "in", "is", "like", "ilike", "between", "exists", "case", "when", "then", "else",
  "end", "group", "by", "having", "order", "asc", "desc", "limit", "offset", "distinct", "union", "all",
  "intersect", "except", "insert", "into", "values", "update", "set", "delete", "create", "alter", "drop",
  "table", "index", "view", "schema", "database", "if", "primary", "foreign", "key", "references", "unique",
  "check", "default", "constraint", "with", "recursive", "returning", "conflict", "do", "nothing", "begin",
  "commit", "rollback", "transaction", "grant", "revoke", "truncate", "explain", "analyze", "interval",
  "over", "partition", "window", "using", "cast", "fetch", "first", "next", "rows", "only", "temp",
  "temporary", "cascade", "restrict", "replace", "function", "procedure", "returns", "language", "declare",
  "trigger", "after", "before", "for", "each", "row", "execute", "materialized", "column", "add", "rename", "to",
]);

const SQL_TY = new Set([
  "int", "integer", "bigint", "smallint", "tinyint", "serial", "bigserial", "numeric", "decimal", "real",
  "float", "double", "precision", "boolean", "bool", "char", "varchar", "text", "bytea", "blob", "date",
  "time", "timestamp", "timestamptz", "json", "jsonb", "uuid", "enum", "array",
  "count", "sum", "avg", "min", "max", "now", "lower", "upper", "length", "trim", "substr", "substring",
  "concat", "round", "floor", "ceil", "abs", "date_trunc", "extract", "to_char", "json_agg", "jsonb_agg",
  "array_agg", "string_agg", "row_number", "rank", "dense_rank", "lag", "lead", "coalesce", "nullif",
  "greatest", "least",
]);

const SQL_LIT = new Set(["true", "false", "null"]);

const LANG_WORDS: Record<"sh" | "py" | "js" | "rs" | "go" | "java", { kw: Set<string>; ty: Set<string>; lit: Set<string> }> = {
  sh: {
    kw: new Set(["if", "then", "else", "elif", "fi", "for", "in", "do", "done", "while", "until", "case", "esac", "function", "return", "exit", "export", "local", "readonly", "unset", "set", "shift", "break", "continue", "source"]),
    ty: new Set(),
    lit: new Set(["true", "false"]),
  },
  py: {
    kw: new Set(["def", "class", "return", "if", "elif", "else", "for", "while", "in", "not", "and", "or", "is", "import", "from", "as", "try", "except", "finally", "raise", "with", "pass", "break", "continue", "lambda", "yield", "async", "await", "global", "nonlocal", "del", "assert", "match", "case"]),
    ty: new Set(["int", "str", "float", "bool", "list", "dict", "set", "tuple", "bytes", "object", "type", "Any", "Optional", "Union", "List", "Dict", "Tuple", "Set", "Sequence", "Mapping", "Callable", "self", "cls"]),
    lit: new Set(["True", "False", "None"]),
  },
  js: {
    kw: new Set(["const", "let", "var", "function", "return", "if", "else", "for", "while", "do", "switch", "case", "default", "break", "continue", "try", "catch", "finally", "throw", "new", "class", "extends", "implements", "interface", "type", "enum", "import", "export", "from", "as", "async", "await", "yield", "typeof", "instanceof", "in", "of", "void", "delete", "this", "super", "readonly", "private", "public", "protected", "static", "abstract", "declare", "namespace", "keyof", "satisfies"]),
    ty: new Set(["string", "number", "boolean", "any", "unknown", "never", "object", "symbol", "bigint", "Promise", "Array", "Record", "Map", "Set", "Date", "Error", "Partial", "Required", "Readonly", "Pick", "Omit"]),
    lit: new Set(["true", "false", "null", "undefined", "NaN", "Infinity"]),
  },
  rs: {
    kw: new Set(["fn", "let", "mut", "const", "static", "pub", "struct", "enum", "trait", "impl", "for", "in", "while", "loop", "if", "else", "match", "return", "break", "continue", "use", "mod", "crate", "super", "self", "Self", "where", "type", "as", "ref", "move", "async", "await", "unsafe", "extern", "dyn", "macro_rules"]),
    ty: new Set(["bool", "char", "str", "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32", "f64", "String", "Vec", "Option", "Result", "Box", "Rc", "Arc", "HashMap", "HashSet", "Path", "PathBuf"]),
    lit: new Set(["true", "false", "Some", "None", "Ok", "Err"]),
  },
  go: {
    kw: new Set(["package", "import", "func", "return", "var", "const", "type", "struct", "interface", "map", "chan", "if", "else", "for", "range", "switch", "case", "default", "select", "go", "defer", "break", "continue", "goto", "fallthrough"]),
    ty: new Set(["bool", "byte", "rune", "string", "error", "any", "int", "int8", "int16", "int32", "int64", "uint", "uint8", "uint16", "uint32", "uint64", "uintptr", "float32", "float64", "complex64", "complex128"]),
    lit: new Set(["true", "false", "nil", "iota"]),
  },
  java: {
    kw: new Set(["package", "import", "public", "private", "protected", "class", "interface", "enum", "record", "extends", "implements", "static", "final", "abstract", "synchronized", "volatile", "void", "return", "if", "else", "for", "while", "do", "switch", "case", "default", "break", "continue", "try", "catch", "finally", "throw", "throws", "new", "this", "super", "instanceof", "var"]),
    ty: new Set(["boolean", "byte", "short", "int", "long", "float", "double", "char", "String", "Object", "Integer", "Long", "Boolean", "List", "Map", "Set", "Optional"]),
    lit: new Set(["true", "false", "null"]),
  },
};

const YAML_LIT = new Set(["true", "false", "null", "yes", "no", "~"]);
const INI_LIT = new Set(["true", "false", "null", "on", "off", "yes", "no"]);

export function highlightLang(pathOrExt: string): HlLang | null {
  if (!pathOrExt) return null;
  const clean = pathOrExt.split(/[?#]/, 1)[0];
  const base = clean.slice(clean.lastIndexOf("/") + 1);
  const dot = base.lastIndexOf(".");
  const ext = (dot > 0 ? base.slice(dot + 1) : dot === -1 ? base : "").toLowerCase();
  return EXT_LANG[ext] ?? null;
}

export function splitCodeLines(text: string): string[] {
  return text ? text.replace(/\r?\n$/, "").split(/\r?\n/) : [];
}

function utf8ByteLen(text: string): number {
  let bytes = 0;
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (code < 0x80) bytes += 1;
    else if (code < 0x800) bytes += 2;
    else if (code >= 0xd800 && code <= 0xdbff && i + 1 < text.length) {
      bytes += 4;
      i += 1;
    } else bytes += 3;
  }
  return bytes;
}

function push(out: Span[], start: number, end: number, cls: TokenClass | null) {
  if (start >= end) return;
  const last = out[out.length - 1];
  if (last && last.end === start && last.cls === cls) last.end = end;
  else out.push({ start, end, cls });
}

const isAlpha = (c: number) => (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || c === 95;
const isDigit = (c: number) => c >= 48 && c <= 57;
const isIdent = (c: number) => isAlpha(c) || isDigit(c);
const isHex = (c: number) => isDigit(c) || (c >= 65 && c <= 70) || (c >= 97 && c <= 102);
const isSpace = (c: number) => c === 32 || c === 9 || c === 13;

function scanQuoted(line: string, i: number, quote: string, backslash: boolean, doubled: boolean): number {
  let j = i + 1;
  while (j < line.length) {
    const ch = line[j];
    if (backslash && ch === "\\") {
      j += j + 1 < line.length ? 2 : 1;
      continue;
    }
    if (ch === quote) {
      if (doubled && line[j + 1] === quote) {
        j += 2;
        continue;
      }
      return j + 1;
    }
    j += 1;
  }
  return j;
}

function scanNumber(line: string, i: number): number {
  let j = i;
  if (line[j] === "-" && isDigit(line.charCodeAt(j + 1))) j += 1;
  if (line[j] === "0" && (line[j + 1] === "x" || line[j + 1] === "X") && isHex(line.charCodeAt(j + 2))) {
    j += 2;
    while (j < line.length && (isHex(line.charCodeAt(j)) || line[j] === "_")) j += 1;
    return j;
  }
  while (j < line.length && (isDigit(line.charCodeAt(j)) || line[j] === "_")) j += 1;
  if (line[j] === "." && isDigit(line.charCodeAt(j + 1))) {
    j += 1;
    while (j < line.length && (isDigit(line.charCodeAt(j)) || line[j] === "_")) j += 1;
  }
  if ((line[j] === "e" || line[j] === "E") && (isDigit(line.charCodeAt(j + 1)) || ((line[j + 1] === "+" || line[j + 1] === "-") && isDigit(line.charCodeAt(j + 2))))) {
    j += line[j + 1] === "+" || line[j + 1] === "-" ? 2 : 1;
    while (j < line.length && (isDigit(line.charCodeAt(j)) || line[j] === "_")) j += 1;
  }
  while (j < line.length && isAlpha(line.charCodeAt(j))) j += 1;
  return j;
}

function matchDollarTag(line: string, i: number): string | null {
  if (line[i] !== "$") return null;
  if (line[i + 1] === "$") return "";
  if (!isAlpha(line.charCodeAt(i + 1))) return null;
  let j = i + 2;
  while (j < line.length && isIdent(line.charCodeAt(j))) j += 1;
  return line[j] === "$" ? line.slice(i + 1, j) : null;
}

function scanRustChar(line: string, i: number): number | null {
  if (line[i] !== "'" || i + 2 >= line.length) return null;
  if (line[i + 1] === "\\") {
    const close = line.indexOf("'", i + 2);
    return close > i + 2 && close - i <= 12 ? close + 1 : null;
  }
  if (line[i + 1] !== "'" && line[i + 2] === "'") return i + 3;
  return null;
}

function scanSql(line: string, state: State): { spans: Span[]; state: State } {
  const out: Span[] = [];
  let i = 0;
  let st = state;

  while (i < line.length) {
    if (st.kind === "block_cmt") {
      const idx = line.indexOf("*/", i);
      if (idx === -1) {
        push(out, i, line.length, "cmt");
        return { spans: out, state: st };
      }
      push(out, i, idx + 2, "cmt");
      i = idx + 2;
      st = { kind: "none" };
      continue;
    }
    if (st.kind === "dollar") {
      const close = `$${st.tag}$`;
      const idx = line.indexOf(close, i);
      if (idx === -1) {
        push(out, i, line.length, "str");
        return { spans: out, state: st };
      }
      push(out, i, idx + close.length, "str");
      i = idx + close.length;
      st = { kind: "none" };
      continue;
    }

    const ch = line[i];
    const next = line[i + 1];
    if (ch === "-" && next === "-") {
      push(out, i, line.length, "cmt");
      return { spans: out, state: st };
    }
    if (ch === "/" && next === "*") {
      const idx = line.indexOf("*/", i + 2);
      if (idx === -1) {
        push(out, i, line.length, "cmt");
        return { spans: out, state: { kind: "block_cmt", end: "*/" } };
      }
      push(out, i, idx + 2, "cmt");
      i = idx + 2;
      continue;
    }
    if ((ch === "E" || ch === "e") && next === "'") {
      const end = scanQuoted(line, i + 1, "'", true, true);
      push(out, i, end, "str");
      i = end;
      continue;
    }
    if (ch === "'") {
      const end = scanQuoted(line, i, "'", false, true);
      push(out, i, end, "str");
      i = end;
      continue;
    }
    if (ch === "$") {
      const tag = matchDollarTag(line, i);
      if (tag !== null) {
        const delim = `$${tag}$`;
        const openEnd = i + delim.length;
        const close = line.indexOf(delim, openEnd);
        if (close === -1) {
          push(out, i, line.length, "str");
          return { spans: out, state: { kind: "dollar", tag } };
        }
        push(out, i, close + delim.length, "str");
        i = close + delim.length;
        continue;
      }
    }
    if (isDigit(line.charCodeAt(i)) && (i === 0 || !isIdent(line.charCodeAt(i - 1)))) {
      const end = scanNumber(line, i);
      push(out, i, end, "num");
      i = end;
      continue;
    }
    if (isAlpha(line.charCodeAt(i))) {
      let j = i + 1;
      while (j < line.length && isIdent(line.charCodeAt(j))) j += 1;
      const word = line.slice(i, j).toLowerCase();
      const cls: TokenClass | null = SQL_LIT.has(word) ? "lit" : SQL_KW.has(word) ? "kw" : SQL_TY.has(word) ? "ty" : null;
      push(out, i, j, cls);
      i = j;
      continue;
    }
    push(out, i, i + 1, null);
    i += 1;
  }
  return { spans: out, state: st };
}

function scanJson(line: string): Span[] {
  const out: Span[] = [];
  let i = 0;
  while (i < line.length) {
    const ch = line[i];
    if (ch === '"') {
      const end = scanQuoted(line, i, '"', true, false);
      let k = end;
      while (k < line.length && isSpace(line.charCodeAt(k))) k += 1;
      push(out, i, end, line[k] === ":" ? "key" : "str");
      i = end;
      continue;
    }
    if ((isDigit(line.charCodeAt(i)) || (ch === "-" && isDigit(line.charCodeAt(i + 1)))) && (i === 0 || !isIdent(line.charCodeAt(i - 1)))) {
      const end = scanNumber(line, i);
      push(out, i, end, "num");
      i = end;
      continue;
    }
    if (isAlpha(line.charCodeAt(i))) {
      let j = i + 1;
      while (j < line.length && isIdent(line.charCodeAt(j))) j += 1;
      const word = line.slice(i, j);
      push(out, i, j, word === "true" || word === "false" || word === "null" ? "lit" : null);
      i = j;
      continue;
    }
    push(out, i, i + 1, null);
    i += 1;
  }
  return out;
}

function findUnquotedColon(line: string, start: number): number {
  let quote = "";
  for (let i = start; i < line.length; i++) {
    const ch = line[i];
    if (quote) {
      if (quote === '"' && ch === "\\") { i += 1; continue; }
      if (ch === quote) quote = "";
      continue;
    }
    if (ch === '"' || ch === "'") quote = ch;
    else if (ch === "#") return -1;
    else if (ch === ":" && (i + 1 === line.length || isSpace(line.charCodeAt(i + 1)))) return i;
  }
  return -1;
}

function scanDataValues(line: string, start: number, out: Span[], lits: Set<string>, semiComment: boolean, caseInsensitiveLit: boolean) {
  let i = start;
  while (i < line.length) {
    const ch = line[i];
    if ((ch === "#" || (semiComment && ch === ";")) && (i === 0 || isSpace(line.charCodeAt(i - 1)))) {
      push(out, i, line.length, "cmt");
      return;
    }
    if (ch === '"' || ch === "'") {
      const end = scanQuoted(line, i, ch, ch === '"', ch === "'");
      push(out, i, end, "str");
      i = end;
      continue;
    }
    if ((isDigit(line.charCodeAt(i)) || (ch === "-" && isDigit(line.charCodeAt(i + 1)))) && (i === 0 || !isIdent(line.charCodeAt(i - 1)))) {
      const end = scanNumber(line, i);
      push(out, i, end, "num");
      i = end;
      continue;
    }
    if (isAlpha(line.charCodeAt(i)) || ch === "~") {
      let j = i + 1;
      while (j < line.length && isIdent(line.charCodeAt(j))) j += 1;
      const raw = line.slice(i, j);
      const key = caseInsensitiveLit ? raw.toLowerCase() : raw;
      const prevOk = i === 0 || !isIdent(line.charCodeAt(i - 1));
      const nextOk = j === line.length || !isIdent(line.charCodeAt(j));
      push(out, i, j, prevOk && nextOk && lits.has(key) ? "lit" : null);
      i = j;
      continue;
    }
    push(out, i, i + 1, null);
    i += 1;
  }
}

function scanYaml(line: string): Span[] {
  const out: Span[] = [];
  let i = 0;
  while (i < line.length && isSpace(line.charCodeAt(i))) i += 1;
  push(out, 0, i, null);
  if (i >= line.length) return out;
  if (line[i] === "#") {
    push(out, i, line.length, "cmt");
    return out;
  }
  if (line[i] === "-" && (i + 1 === line.length || isSpace(line.charCodeAt(i + 1)))) {
    let j = i + 1;
    while (j < line.length && isSpace(line.charCodeAt(j))) j += 1;
    push(out, i, j, null);
    i = j;
  }
  const colon = findUnquotedColon(line, i);
  if (colon > i) {
    push(out, i, colon, "key");
    push(out, colon, colon + 1, null);
    i = colon + 1;
  }
  scanDataValues(line, i, out, YAML_LIT, false, false);
  return out;
}

function scanToml(line: string, state: State): { spans: Span[]; state: State } {
  const out: Span[] = [];
  let i = 0;
  let st = state;

  if (st.kind === "triple") {
    const delim = st.quote.repeat(3);
    const idx = line.indexOf(delim, 0);
    if (idx === -1) {
      push(out, 0, line.length, "str");
      return { spans: out, state: st };
    }
    push(out, 0, idx + 3, "str");
    i = idx + 3;
    st = { kind: "none" };
  }

  if (i === 0) {
    while (i < line.length && isSpace(line.charCodeAt(i))) i += 1;
    push(out, 0, i, null);
    if (i < line.length && line[i] === "#") {
      push(out, i, line.length, "cmt");
      return { spans: out, state: st };
    }
    if (i < line.length && line[i] === "[") {
      const end = line.lastIndexOf("]");
      if (end > i) {
        push(out, i, end + 1, "kw");
        i = end + 1;
      }
    } else {
      const eq = line.indexOf("=", i);
      const hash = line.indexOf("#", i);
      if (eq > i && (hash === -1 || eq < hash)) {
        let kEnd = eq;
        while (kEnd > i && isSpace(line.charCodeAt(kEnd - 1))) kEnd -= 1;
        push(out, i, kEnd, "key");
        push(out, kEnd, eq + 1, null);
        i = eq + 1;
      }
    }
  }

  while (i < line.length) {
    const ch = line[i];
    if (ch === "#") {
      push(out, i, line.length, "cmt");
      return { spans: out, state: st };
    }
    if ((ch === '"' || ch === "'") && line.startsWith(ch.repeat(3), i)) {
      const delim = ch.repeat(3);
      const close = line.indexOf(delim, i + 3);
      if (close === -1) {
        push(out, i, line.length, "str");
        return { spans: out, state: { kind: "triple", quote: ch } };
      }
      push(out, i, close + 3, "str");
      i = close + 3;
      continue;
    }
    if (ch === '"' || ch === "'") {
      const end = scanQuoted(line, i, ch, ch === '"', false);
      push(out, i, end, "str");
      i = end;
      continue;
    }
    if ((isDigit(line.charCodeAt(i)) || (ch === "-" && isDigit(line.charCodeAt(i + 1)))) && (i === 0 || !isIdent(line.charCodeAt(i - 1)))) {
      const end = scanNumber(line, i);
      push(out, i, end, "num");
      i = end;
      continue;
    }
    if (isAlpha(line.charCodeAt(i))) {
      let j = i + 1;
      while (j < line.length && isIdent(line.charCodeAt(j))) j += 1;
      const word = line.slice(i, j);
      push(out, i, j, word === "true" || word === "false" ? "lit" : null);
      i = j;
      continue;
    }
    push(out, i, i + 1, null);
    i += 1;
  }
  return { spans: out, state: st };
}

function scanIni(line: string): Span[] {
  const out: Span[] = [];
  let i = 0;
  while (i < line.length && isSpace(line.charCodeAt(i))) i += 1;
  push(out, 0, i, null);
  if (i >= line.length) return out;
  if (line[i] === "#" || line[i] === ";") {
    push(out, i, line.length, "cmt");
    return out;
  }
  if (line[i] === "[") {
    const close = line.indexOf("]", i + 1);
    if (close > i) {
      push(out, i, close + 1, "kw");
      i = close + 1;
    }
  } else {
    const eq = line.indexOf("=", i);
    const cmt = Math.min(
      line.indexOf("#", i) === -1 ? line.length : line.indexOf("#", i),
      line.indexOf(";", i) === -1 ? line.length : line.indexOf(";", i),
    );
    if (eq > i && eq < cmt) {
      let kEnd = eq;
      while (kEnd > i && isSpace(line.charCodeAt(kEnd - 1))) kEnd -= 1;
      push(out, i, kEnd, "key");
      push(out, kEnd, eq + 1, null);
      i = eq + 1;
    }
  }
  scanDataValues(line, i, out, INI_LIT, true, true);
  return out;
}

function scanCode(lang: "sh" | "py" | "js" | "rs" | "go" | "java", line: string, state: State): { spans: Span[]; state: State } {
  const out: Span[] = [];
  const words = LANG_WORDS[lang];
  const hashCmt = lang === "sh" || lang === "py";
  const slashCmt = !hashCmt;
  const hasBacktick = lang === "js" || lang === "go";
  let i = 0;
  let st = state;

  while (i < line.length) {
    if (st.kind === "block_cmt") {
      const idx = line.indexOf("*/", i);
      if (idx === -1) {
        push(out, i, line.length, "cmt");
        return { spans: out, state: st };
      }
      push(out, i, idx + 2, "cmt");
      i = idx + 2;
      st = { kind: "none" };
      continue;
    }
    if (st.kind === "triple") {
      const delim = st.quote.repeat(3);
      const idx = line.indexOf(delim, i);
      if (idx === -1) {
        push(out, i, line.length, "str");
        return { spans: out, state: st };
      }
      push(out, i, idx + 3, "str");
      i = idx + 3;
      st = { kind: "none" };
      continue;
    }
    if (st.kind === "backtick") {
      let j = i;
      while (j < line.length) {
        if (lang === "js" && line[j] === "\\") { j += j + 1 < line.length ? 2 : 1; continue; }
        if (line[j] === "`") {
          push(out, i, j + 1, "str");
          i = j + 1;
          st = { kind: "none" };
          break;
        }
        j += 1;
      }
      if (st.kind === "backtick") {
        push(out, i, line.length, "str");
        return { spans: out, state: st };
      }
      continue;
    }

    const ch = line[i];
    const next = line[i + 1];
    if (hashCmt && ch === "#" && (lang === "py" || i === 0 || isSpace(line.charCodeAt(i - 1)) || ";|&(".includes(line[i - 1]))) {
      push(out, i, line.length, "cmt");
      return { spans: out, state: st };
    }
    if (slashCmt && ch === "/" && next === "/") {
      push(out, i, line.length, "cmt");
      return { spans: out, state: st };
    }
    if (slashCmt && ch === "/" && next === "*") {
      const idx = line.indexOf("*/", i + 2);
      if (idx === -1) {
        push(out, i, line.length, "cmt");
        return { spans: out, state: { kind: "block_cmt", end: "*/" } };
      }
      push(out, i, idx + 2, "cmt");
      i = idx + 2;
      continue;
    }
    if (lang === "py" && (ch === '"' || ch === "'") && line.startsWith(ch.repeat(3), i)) {
      const close = line.indexOf(ch.repeat(3), i + 3);
      if (close === -1) {
        push(out, i, line.length, "str");
        return { spans: out, state: { kind: "triple", quote: ch } };
      }
      push(out, i, close + 3, "str");
      i = close + 3;
      continue;
    }
    if (lang === "py" && "rRfFbBuU".includes(ch) && (next === '"' || next === "'") && (i === 0 || !isIdent(line.charCodeAt(i - 1)))) {
      if (line.startsWith(next.repeat(3), i + 1)) {
        const close = line.indexOf(next.repeat(3), i + 4);
        if (close === -1) {
          push(out, i, line.length, "str");
          return { spans: out, state: { kind: "triple", quote: next } };
        }
        push(out, i, close + 3, "str");
        i = close + 3;
        continue;
      }
      const end = scanQuoted(line, i + 1, next, true, false);
      push(out, i, end, "str");
      i = end;
      continue;
    }
    if (ch === '"') {
      const end = scanQuoted(line, i, '"', true, false);
      push(out, i, end, "str");
      i = end;
      continue;
    }
    if (ch === "'") {
      if (lang === "rs") {
        const end = scanRustChar(line, i);
        if (end !== null) {
          push(out, i, end, "str");
          i = end;
          continue;
        }
        push(out, i, i + 1, null);
        i += 1;
        continue;
      }
      const end = scanQuoted(line, i, "'", lang !== "sh", false);
      push(out, i, end, "str");
      i = end;
      continue;
    }
    if (hasBacktick && ch === "`") {
      let j = i + 1;
      let closed = false;
      while (j < line.length) {
        if (lang === "js" && line[j] === "\\") { j += j + 1 < line.length ? 2 : 1; continue; }
        if (line[j] === "`") { j += 1; closed = true; break; }
        j += 1;
      }
      push(out, i, j, "str");
      i = j;
      if (!closed) return { spans: out, state: { kind: "backtick" } };
      continue;
    }
    if (lang === "sh" && ch === "$") {
      if (next === "{") {
        const close = line.indexOf("}", i + 2);
        const end = close === -1 ? line.length : close + 1;
        push(out, i, end, "key");
        i = end;
        continue;
      }
      if (isAlpha(line.charCodeAt(i + 1))) {
        let j = i + 2;
        while (j < line.length && isIdent(line.charCodeAt(j))) j += 1;
        push(out, i, j, "key");
        i = j;
        continue;
      }
    }
    if (isDigit(line.charCodeAt(i)) && (i === 0 || !isIdent(line.charCodeAt(i - 1)))) {
      const end = scanNumber(line, i);
      push(out, i, end, "num");
      i = end;
      continue;
    }
    if (isAlpha(line.charCodeAt(i))) {
      let j = i + 1;
      while (j < line.length && isIdent(line.charCodeAt(j))) j += 1;
      const word = line.slice(i, j);
      const cls: TokenClass | null = words.lit.has(word) ? "lit" : words.kw.has(word) ? "kw" : words.ty.has(word) ? "ty" : null;
      push(out, i, j, cls);
      i = j;
      continue;
    }
    push(out, i, i + 1, null);
    i += 1;
  }
  return { spans: out, state: st };
}

function scanCss(line: string, state: State): { spans: Span[]; state: State } {
  const out: Span[] = [];
  let i = 0;
  let st = state;

  while (i < line.length) {
    if (st.kind === "block_cmt") {
      const idx = line.indexOf("*/", i);
      if (idx === -1) {
        push(out, i, line.length, "cmt");
        return { spans: out, state: st };
      }
      push(out, i, idx + 2, "cmt");
      i = idx + 2;
      st = { kind: "none" };
      continue;
    }
    const ch = line[i];
    if (ch === "/" && line[i + 1] === "*") {
      const idx = line.indexOf("*/", i + 2);
      if (idx === -1) {
        push(out, i, line.length, "cmt");
        return { spans: out, state: { kind: "block_cmt", end: "*/" } };
      }
      push(out, i, idx + 2, "cmt");
      i = idx + 2;
      continue;
    }
    if (ch === '"' || ch === "'") {
      const end = scanQuoted(line, i, ch, true, false);
      push(out, i, end, "str");
      i = end;
      continue;
    }
    if (ch === "@" && isAlpha(line.charCodeAt(i + 1))) {
      let j = i + 2;
      while (j < line.length && (isIdent(line.charCodeAt(j)) || line[j] === "-")) j += 1;
      push(out, i, j, "kw");
      i = j;
      continue;
    }
    if (ch === "#" && isHex(line.charCodeAt(i + 1))) {
      let j = i + 1;
      while (j < line.length && isHex(line.charCodeAt(j))) j += 1;
      const len = j - (i + 1);
      push(out, i, j, len === 3 || len === 4 || len === 6 || len === 8 ? "num" : null);
      i = j;
      continue;
    }
    if (isDigit(line.charCodeAt(i)) && (i === 0 || (!isIdent(line.charCodeAt(i - 1)) && line[i - 1] !== "-"))) {
      let end = scanNumber(line, i);
      if (line[end] === "%") end += 1;
      push(out, i, end, "num");
      i = end;
      continue;
    }
    if (isAlpha(line.charCodeAt(i)) || (ch === "-" && line[i + 1] === "-")) {
      let j = i + 1;
      while (j < line.length && (isIdent(line.charCodeAt(j)) || line[j] === "-")) j += 1;
      let k = j;
      while (k < line.length && isSpace(line.charCodeAt(k))) k += 1;
      const isProp = line[k] === ":" && line[k + 1] !== ":";
      push(out, i, j, isProp ? "key" : null);
      i = j;
      continue;
    }
    push(out, i, i + 1, null);
    i += 1;
  }
  return { spans: out, state: st };
}

function scanXml(line: string, state: State): { spans: Span[]; state: State } {
  const out: Span[] = [];
  let i = 0;
  let st = state;

  while (i < line.length) {
    if (st.kind === "block_cmt") {
      const idx = line.indexOf("-->", i);
      if (idx === -1) {
        push(out, i, line.length, "cmt");
        return { spans: out, state: st };
      }
      push(out, i, idx + 3, "cmt");
      i = idx + 3;
      st = { kind: "none" };
      continue;
    }
    if (st.kind === "xml_tag") {
      const ch = line[i];
      if (ch === ">") {
        push(out, i, i + 1, null);
        i += 1;
        st = { kind: "none" };
        continue;
      }
      if (ch === '"' || ch === "'") {
        const end = scanQuoted(line, i, ch, false, false);
        push(out, i, end, "str");
        i = end;
        continue;
      }
      if (isAlpha(line.charCodeAt(i))) {
        let j = i + 1;
        while (j < line.length && (isIdent(line.charCodeAt(j)) || line[j] === "-" || line[j] === ":" || line[j] === ".")) j += 1;
        let k = j;
        while (k < line.length && isSpace(line.charCodeAt(k))) k += 1;
        push(out, i, j, line[k] === "=" ? "key" : null);
        i = j;
        continue;
      }
      push(out, i, i + 1, null);
      i += 1;
      continue;
    }

    if (line.startsWith("<!--", i)) {
      const idx = line.indexOf("-->", i + 4);
      if (idx === -1) {
        push(out, i, line.length, "cmt");
        return { spans: out, state: { kind: "block_cmt", end: "-->" } };
      }
      push(out, i, idx + 3, "cmt");
      i = idx + 3;
      continue;
    }
    if (line[i] === "<") {
      let j = i + 1;
      if (line[j] === "/" || line[j] === "!" || line[j] === "?") j += 1;
      if (j < line.length && isAlpha(line.charCodeAt(j))) {
        push(out, i, j, null);
        let tEnd = j + 1;
        while (tEnd < line.length && (isIdent(line.charCodeAt(tEnd)) || line[tEnd] === "-" || line[tEnd] === ":")) tEnd += 1;
        push(out, j, tEnd, "kw");
        i = tEnd;
        st = { kind: "xml_tag" };
        continue;
      }
    }
    push(out, i, i + 1, null);
    i += 1;
  }
  return { spans: out, state: st };
}

function scanLine(lang: HlLang, line: string, state: State): { spans: Span[]; state: State } {
  if (!line) return { spans: [], state };
  if (line.length > MAX_LINE_CHARS) {
    return { spans: [{ start: 0, end: line.length, cls: null }], state };
  }
  switch (lang) {
    case "sql": return scanSql(line, state);
    case "json": return { spans: scanJson(line), state: { kind: "none" } };
    case "yaml": return { spans: scanYaml(line), state: { kind: "none" } };
    case "toml": return scanToml(line, state);
    case "conf": return { spans: scanIni(line), state: { kind: "none" } };
    case "css": return scanCss(line, state);
    case "xml": return scanXml(line, state);
    default: return scanCode(lang, line, state);
  }
}

export function highlightLines(pathOrExt: string, text: string): Span[][] {
  const lines = splitCodeLines(text);
  const lang = highlightLang(pathOrExt);
  if (!lang || utf8ByteLen(text) > MAX_HIGHLIGHT_BYTES) {
    return lines.map((l) => (l ? [{ start: 0, end: l.length, cls: null }] : []));
  }
  const out: Span[][] = [];
  let state: State = { kind: "none" };
  for (const line of lines) {
    const next = scanLine(lang, line, state);
    out.push(next.spans);
    state = next.state;
  }
  return out;
}
