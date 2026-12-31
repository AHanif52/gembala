/// FR-126 Panel Folder (TECH 71.3): pure helpers for FolderPanel.svelte.
import { translate, type Lang } from "./i18n/index.ts";

/// Last change as pen 102 shows it: "baru aja", "2 mnt lalu", "3 jam lalu" (today), "kemarin", then "12 Des"
/// (with the year when it isn't this year). `now` and `sec` are unix seconds; days are local calendar days.
export function ago(sec: number, now: number, lang: Lang): string {
  if (!sec) return "—";
  const d = Math.max(0, now - sec);
  if (d < 60) return translate(lang, "folder.justNow");
  const day = (s: number) => { const x = new Date(s * 1000); return new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime(); };
  const days = Math.round((day(now) - day(sec)) / 86_400_000);
  if (days === 0) return d < 3600 ? translate(lang, "folder.minutesAgo", { n: Math.floor(d / 60) }) : translate(lang, "folder.hoursAgo", { n: Math.floor(d / 3600) });
  if (days === 1) return translate(lang, "folder.yesterday");
  const at = new Date(sec * 1000);
  const year = at.getFullYear() !== new Date(now * 1000).getFullYear();
  return at.toLocaleDateString(lang === "id" ? "id-ID" : "en-US", { day: "numeric", month: "short", ...(year ? { year: "numeric" } : {}) }).replace(".", "");
}

/// Breadcrumb from `dir.list`'s `path` (absolute) and `display_path` (relative to the root the daemon lets us see).
/// The first crumb is the root itself; nothing above it is offered, since the daemon would answer `outside_cwd`.
export function crumbs(path: string, display: string): { name: string; path: string }[] {
  const segs = display.split("/").filter((s) => s && s !== ".");
  const tail = segs.length ? "/" + segs.join("/") : "";
  const base = tail && path.endsWith(tail) ? path.slice(0, -tail.length) : path;
  const root = { name: base.split("/").filter(Boolean).at(-1) ?? "/", path: base || "/" };
  if (base === path) return [root];
  return [root, ...segs.map((name, i) => ({ name, path: base + "/" + segs.slice(0, i + 1).join("/") }))];
}

/// "412 B", "18 KB", "2,1 MB": one decimal under 10 of a unit, none above (same rule as hosts.ts `gb`)
export function size(bytes: number, lang = "id"): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes;
  let u = 0;
  while (v >= 1024 && u < units.length - 1) {
    v /= 1024;
    u++;
  }
  const digits = u && v < 10 ? 1 : 0;
  return `${v.toLocaleString(lang, { maximumFractionDigits: digits, minimumFractionDigits: 0 })} ${units[u]}`;
}

/// Path of an entry inside the listed folder
export const join = (dir: string, name: string) => (dir.endsWith("/") ? dir + name : dir + "/" + name);
