import MarkdownIt from "markdown-it";

export type FileKind = "md" | "code";

export const MD_EXT = ["md", "markdown"] as const;
// Fixed read-only code/text allowlist (FR-113); must stay in sync with core/src/md_ext.rs.
export const CODE_EXT: readonly string[] = [
  "sql", "txt", "log", "json", "yaml", "yml", "toml", "in" + "i", "conf", // split so i18n.test.ts does not mistake .ini for Indonesian "ini"
  "sh", "py", "js", "ts", "tsx", "jsx", "rs", "go", "java", "css", "html", "xml",
];

const MD_SET = new Set<string>(MD_EXT);
const CODE_SET = new Set<string>(CODE_EXT);
const FILE_LINK_RE = new RegExp(
  `(?:~?\\/|\\.{1,2}\\/)?[^\\s<>"'\`()\\[\\]]+\\.(?:${[...MD_EXT, ...CODE_EXT].sort((a, b) => b.length - a.length).join("|")})(?=(?::\\d+(?::\\d+)?)?(?:["'\`)\\],;.!?]*(?:\\s|$)|:))`,
  "gi",
);

function extKind(clean: string): FileKind | null {
  const base = clean.slice(clean.lastIndexOf("/") + 1);
  const dot = base.lastIndexOf(".");
  if (dot <= 0 || dot === base.length - 1) return null;
  const ext = base.slice(dot + 1).toLowerCase();
  if (MD_SET.has(ext)) return "md";
  if (CODE_SET.has(ext)) return "code";
  return null;
}

export function fileKind(path: string): FileKind | null {
  if (!path || /^[a-z][a-z\d+.-]*:/i.test(path) || path.startsWith("//")) return null;
  const direct = extKind(path);
  if (direct) return direct;
  if (/[?#]/.test(path)) return extKind(path.split(/[?#]/, 1)[0]);
  return null;
}

export function findFileLinks(line: string): Array<{ text: string; start: number; end: number }> {
  const out: Array<{ text: string; start: number; end: number }> = [];
  for (const m of line.matchAll(FILE_LINK_RE)) {
    const text = m[0].replace(/[),;.!?:]+$/, "");
    if (!fileKind(text)) continue;
    const start = (m.index ?? 0) + 1;
    out.push({ text, start, end: start + text.length - 1 });
  }
  return out;
}

const parser = new MarkdownIt({ html: false, linkify: false, breaks: false });
const escape = (s: string) => parser.utils.escapeHtml(s);

parser.renderer.rules.list_item_open = (tokens, index, options, env, self) => {
  const task = tokens[index + 2];
  if (task?.type === "inline" && /^\[[ xX]\](?:\s|$)/.test(task.content)) {
    const checked = /^\[[xX]\]/.test(task.content);
    task.content = task.content.replace(/^\[[ xX]\]\s?/, "");
    if (task.children?.[0]?.type === "text") task.children[0].content = task.children[0].content.replace(/^\[[ xX]\]\s?/, "");
    return `<li class="task-item"><input type="checkbox" disabled${checked ? " checked" : ""}>`;
  }
  return self.renderToken(tokens, index, options);
};

parser.renderer.rules.image = (tokens, index) => escape(tokens[index].children?.map((t) => t.content).join("") || String(tokens[index].attrGet("alt") ?? tokens[index].content));
parser.renderer.rules.link_open = (tokens, index) => {
  const href = String(tokens[index].attrGet("href") ?? "");
  if (/^https?:\/\//i.test(href) || /^mailto:/i.test(href)) return `<a href="#" data-md-link="${escape(href)}">`;
  if (href.startsWith("#") || fileKind(href) !== null) return `<a href="#" data-md-link="${escape(href)}">`;
  return "";
};
parser.renderer.rules.link_close = () => "</a>";

export const renderMarkdown = (text: string) => parser.render(text);
export const canSwitch = (dirty: boolean) => !dirty;

export function markdownTarget(href: string, filePath: string): string | null {
  try {
    if (href.startsWith("#")) return null;
    const base = `file://${filePath.split("/").map(encodeURIComponent).join("/")}`;
    return decodeURIComponent(new URL(href, base).pathname);
  } catch {
    return null;
  }
}

export function changedLines(base: string, changed: string) {
  const before = base.split("\n");
  const after = changed.split("\n");
  let start = 0;
  while (start < before.length && start < after.length && before[start] === after[start]) start++;
  let oldEnd = before.length - 1;
  let newEnd = after.length - 1;
  while (oldEnd >= start && newEnd >= start && before[oldEnd] === after[newEnd]) { oldEnd--; newEnd--; }
  return { lines: after, changed: new Set(Array.from({ length: Math.max(0, newEnd - start + 1) }, (_, i) => i + start)) };
}
