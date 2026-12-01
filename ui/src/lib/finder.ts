// FR-112: where a Markdown file from Finder goes. Pure, no DOM.

const MD = /\.(?:md|markdown)$/i;
export const isMd = (path: string) => MD.test(path);
export const dirOf = (path: string) => path.slice(0, path.lastIndexOf("/")) || "/";

const inside = (root: string, path: string) => {
  const r = root.replace(/\/+$/, "");
  return !!r && path.startsWith(r + "/");
};

export type Place = { kind: "workspace"; ws: number } | { kind: "newtab"; dir: string };

/// Inside an open workspace folder = that workspace (the active one first, else the deepest folder);
/// outside all of them = a new tab in the active workspace, with its shell in the file's folder.
export function placeMd(path: string, roots: string[], active: number): Place {
  const hits = roots.flatMap((r, ws) => (inside(r, path) ? [{ ws, len: r.length }] : []));
  if (!hits.length) return { kind: "newtab", dir: dirOf(path) };
  const best = hits.find((h) => h.ws === active) ?? hits.reduce((a, b) => (b.len > a.len ? b : a));
  return { kind: "workspace", ws: best.ws };
}
