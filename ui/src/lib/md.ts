import MarkdownIt from "markdown-it";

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
  if (href.startsWith("#") || (/\.(?:md|markdown)(?:[?#].*)?$/i.test(href) && !/^[a-z][a-z\d+.-]*:/i.test(href) && !href.startsWith("//"))) return `<a href="#" data-md-link="${escape(href)}">`;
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
