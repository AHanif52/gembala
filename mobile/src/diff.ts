/// Unified diff text from the daemon, cut per file (Gembala.pen A134)
export type File = { path: string; add: number; del: number; lines: { t: " " | "+" | "-" | "@"; s: string }[] };

export function files(diff: string): File[] {
  const out: File[] = [];
  let head = true;
  for (const l of diff.split("\n")) {
    if (l.startsWith("diff --git ")) {
      // `a/x b/x`; a rename shows its new name through `+++` below
      out.push({ path: l.slice(l.lastIndexOf(" b/") + 3), add: 0, del: 0, lines: [] });
      head = true;
      continue;
    }
    const f = out.at(-1);
    if (!f) continue;
    if (l.startsWith("@@")) {
      head = false;
      if (f.lines.length) f.lines.push({ t: "@", s: "" });
    } else if (head) {
      if (l.startsWith("+++ b/")) f.path = l.slice(6);
    } else if (l[0] === "+" || l[0] === "-") {
      f[l[0] === "+" ? "add" : "del"]++;
      f.lines.push({ t: l[0], s: l.slice(1) });
    } else if (l[0] === " ") f.lines.push({ t: " ", s: l.slice(1) });
  }
  return out;
}
