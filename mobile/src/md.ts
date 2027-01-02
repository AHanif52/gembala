import MarkdownIt from "markdown-it";

// An agent's answer is not trusted: its HTML stays text, pictures are never fetched, and a link shows its address
// instead of opening it.
const md = new MarkdownIt({ html: false, linkify: false, breaks: true }).disable("image");
md.renderer.rules.link_open = () => "";
md.renderer.rules.link_close = (tokens, i) => {
  let open = i;
  while (tokens[open].type !== "link_open") open--;
  const href = String(tokens[open].attrGet("href") ?? "");
  const label = tokens.slice(open + 1, i).map((x) => x.content).join("");
  return label === href ? "" : ` (${md.utils.escapeHtml(href)})`;
};

export const render = (text: string) => md.render(text);
