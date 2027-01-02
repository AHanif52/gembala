// FR-131 (TECH 84.2, pen 318 and 319): files two working agents both changed, as the daemon's `files.shared` tells them.

export type Range = [number, number]; // first and last line, both included
export type Claim = { pane: number; sure: boolean; ranges: Range[]; at: number };
export type SharedFile = { path: string; overlap: Range[]; who: Claim[]; lines?: number | null; diff?: string };
/** machine ("" = this Mac) → git folder → its shared files */
export type Shared = Record<string, Record<string, SharedFile[]>>;

const clash = (f: SharedFile) => (f.overlap.length ? 0 : 1);

/** What each pane shares, files with clashing lines first */
export function byPane(all: Shared): Record<number, SharedFile[]> {
  const out: Record<number, SharedFile[]> = {};
  for (const f of Object.values(all).flatMap((roots) => Object.values(roots).flat())) for (const c of f.who) (out[c.pane] ??= []).push(f);
  for (const list of Object.values(out)) list.sort((a, b) => clash(a) - clash(b));
  return out;
}

/** "402 sampai 431", "5, 10 sampai 12"; more than three runs end in "…" */
export const spans = (ranges: Range[], to: string) =>
  ranges.slice(0, 3).map(([a, b]) => (a === b ? `${a}` : `${a} ${to} ${b}`)).join(", ") + (ranges.length > 3 ? ", …" : "");

export const count = (ranges: Range[]) => ranges.reduce((n, [a, b]) => n + b - a + 1, 0);

export type Row = { n: number; t: " " | "+" | "-" | "@"; s: string; by: number[] };

/** A file's diff against HEAD, each changed line with who changed it (index in `who`); nobody = it was there before */
export function rows(diff: string, who: Claim[]): Row[] {
  const out: Row[] = [];
  let old = 0, now = 0, inside = false;
  const by = (n: number) => who.flatMap((c, i) => (c.ranges.some(([a, b]) => n >= a && n <= b) ? [i] : []));
  for (const l of diff.split("\n")) {
    const h = l.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/);
    if (h) {
      [old, now] = [Number(h[1]), Number(h[2])];
      if (inside) out.push({ n: 0, t: "@", s: "", by: [] });
      inside = true;
    } else if (!inside) continue;
    else if (l[0] === "+") out.push({ n: now, t: "+", s: l.slice(1), by: by(now++) });
    else if (l[0] === "-") out.push({ n: old++, t: "-", s: l.slice(1), by: by(now) });
    else if (l[0] === " ") (out.push({ n: now++, t: " ", s: l.slice(1), by: [] }), old++);
  }
  return out;
}
