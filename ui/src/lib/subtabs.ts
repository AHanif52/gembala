export type NestedTab = { id: string; parent?: string; opener?: number; helpersOpen?: boolean; shellsOpen?: boolean; grid?: string[]; gridRows?: boolean; gridRatio?: { x: number; y: number } };
/// `tab` = an owner row: `count` = what its rails hold (the `N ▾` chip, 0 = no chip), `open` = the rails are open right now.
/// `pane` = a split pane; on a `rel` row the pane that opened those helpers, so the rail hangs under it.
/// `rel` = one rail: `children` = its helpers (those of one opener, or the ones nobody claims), `subagents` = running subagents.
/// `fold` = the "+N shell" row, `count` = N.
export type SidebarRow<T> = { kind: "tab" | "rel" | "pane" | "fold"; tab: T; count?: number; open?: boolean; pane?: number; children?: T[]; subagents?: number };
/// `approve` = a card waits for the user's OK there: it needs the user just like `blocked`, in its own color (FR-87)
export type HelperDot = "blocked" | "approve" | "working" | "done" | "idle";
const RANK: Record<HelperDot, number> = { blocked: 0, approve: 1, working: 2, done: 3, idle: 4 };
export const needsUser = (d: HelperDot) => d === "blocked" || d === "approve";

/// What a rail holds, for the `N ▾` chip: every helper, plus one "subagents working" line per pane that reports some.
export const relCount = (helpers: number, subagents: number[]) => helpers + subagents.filter((n) => n > 0).length;

/// FR-116 item 4: the owner's dot shows the most urgent of its own status and its helpers', also while the rail is folded.
export const ownerDot = (own: HelperDot, children: HelperDot[]): HelperDot => children.reduce((a, d) => (RANK[d] < RANK[a] ? d : a), own);

export type RelRow<T, I> = { kind: "relHead"; count: number; needs: number } | ({ kind: "rel"; tab: T } & I) | { kind: "relOther"; subagents: number };
/// FR-116: the rows inside one rail. Helpers that need the user first, then working, done not yet seen, the rest (stable:
/// opening order inside a group); the "Others" row only with subagents running.
export function relRows<T, I extends { dot: HelperDot }>(children: T[], subagents: number, info: (t: T) => I): RelRow<T, I>[] {
  const rels = children.map((tab) => ({ kind: "rel" as const, tab, ...info(tab) })).sort((a, b) => RANK[a.dot] - RANK[b.dot]);
  return [
    ...(rels.length ? [{ kind: "relHead" as const, count: rels.length, needs: rels.filter((r) => needsUser(r.dot)).length }] : []),
    ...rels,
    ...(subagents > 0 ? [{ kind: "relOther" as const, subagents }] : []),
  ];
}

/// FR-116 item 5: the link chip, only for something running in another workspace or on another host. A host difference is
/// named by its hosts, otherwise by the workspaces.
export type Place = { ws: string; host: string };
export const crossLink = (from: Place, to: Place): { from: string; to: string; host: boolean } | null =>
  from.host !== to.host ? { from: from.host, to: to.host, host: true } : from.ws !== to.ws ? { from: from.ws, to: to.ws, host: false } : null;

// FR-116 (TECH 65): roots keep their tab order; helpers live only in the rail below their owner, one helper too.
// `helpersOpen` has three states: true/false = the user's choice, undefined = automatic (`auto`: something needs a look).
//
// A tab split by hand (`split`: its agent/busy panes and the idle ones folded into "+N shell") lists a `pane` row per pane
// and a helper hangs right under the pane that opened it (`opener`, the asking pane's id, saved with the tab); helpers nobody
// claims (opened by a pane that is gone, or by the harness) follow the pane rows, and the "+N shell" `fold` row comes last.
export function subtabRows<T extends NestedTab>(tabs: T[], auto: (tab: T) => boolean, subagents: (tab: T, pane?: number) => number = () => 0, split?: (tab: T) => { rows: number[]; folded: number[] } | null): SidebarRow<T>[] {
  const rows: SidebarRow<T>[] = [];
  for (const tab of tabs.filter((t) => !t.parent)) {
    const children = tabs.filter((t) => t.parent === tab.id);
    const sp = split?.(tab) ?? null;
    const listed = sp ? [...sp.rows, ...(tab.shellsOpen ? sp.folded : [])] : [];
    const rail = (children: T[], pane?: number): SidebarRow<T> => ({ kind: "rel", tab, pane, children, subagents: sp && pane === undefined ? 0 : subagents(tab, pane) });
    const body: SidebarRow<T>[] = listed.flatMap((pane) => [{ kind: "pane", tab, pane }, rail(children.filter((t) => t.opener === pane), pane)]);
    body.push(rail(children.filter((t) => t.opener === undefined || !listed.includes(t.opener))));
    const count = relCount(children.length, body.map((r) => r.subagents ?? 0));
    const open = tab.helpersOpen ?? children.some(auto);
    rows.push({ kind: "tab", tab, count, open }, ...body.filter((r) => r.kind !== "rel" || (open && (r.children!.length || r.subagents))));
    if (sp?.folded.length) rows.push({ kind: "fold", tab, count: sp.folded.length });
  }
  return rows;
}

export const GRID_MAX = 4;

/// FR-101 varian B: the saved grid of an owner tab, minus ids that are gone, not its helpers, or duplicated; the owner is
/// always in it, at most 4 ids; fewer than 2 = no grid (`undefined`).
export function cleanGrid(owner: NestedTab, tabs: NestedTab[]): string[] | undefined {
  if (!Array.isArray(owner.grid)) return undefined;
  const ok = (id: unknown) => typeof id === "string" && (id === owner.id || tabs.some((t) => t.id === id && t.parent === owner.id));
  const ids = [...new Set(owner.grid.filter(ok))];
  if (!ids.includes(owner.id)) ids.unshift(owner.id);
  const out = ids.filter((id) => id !== owner.id).slice(0, GRID_MAX - 1);
  out.splice(Math.min(ids.indexOf(owner.id), GRID_MAX - 1), 0, owner.id);
  return out.length < 2 ? undefined : out;
}

export type GridRect = { x: number; y: number; w: number; h: number };
export type GridLine = { axis: "x" | "y"; x: number; y: number; len: number }; // fractions of the grid box
const clampRatio = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? Math.min(0.8, Math.max(0.2, v)) : 0.5);
export const gridRatio = (r?: { x?: number; y?: number }) => ({ x: clampRatio(r?.x), y: clampRatio(r?.y) });

/// One rect per slot. 2 = side by side (or stacked when `rows`); 3 = slot 0 takes the full first side, the other two share
/// the second; 4 = 2x2. `x` is the vertical divider, `y` the horizontal one; with 3 panes the main divider is `x` in
/// columns and `y` in rows, the other axis splits the two small panes.
export function gridRects(n: number, rows = false, ratio?: { x?: number; y?: number }): GridRect[] {
  const { x, y } = gridRatio(ratio);
  if (n <= 1) return [{ x: 0, y: 0, w: 1, h: 1 }];
  if (n === 2) return rows ? [{ x: 0, y: 0, w: 1, h: y }, { x: 0, y, w: 1, h: 1 - y }] : [{ x: 0, y: 0, w: x, h: 1 }, { x, y: 0, w: 1 - x, h: 1 }];
  if (n === 3)
    return rows
      ? [{ x: 0, y: 0, w: 1, h: y }, { x: 0, y, w: x, h: 1 - y }, { x, y, w: 1 - x, h: 1 - y }]
      : [{ x: 0, y: 0, w: x, h: 1 }, { x, y: 0, w: 1 - x, h: y }, { x, y, w: 1 - x, h: 1 - y }];
  return [{ x: 0, y: 0, w: x, h: y }, { x, y: 0, w: 1 - x, h: y }, { x: 0, y, w: x, h: 1 - y }, { x, y, w: 1 - x, h: 1 - y }];
}

/// Draggable dividers of the same layout (the secondary divider of 3 panes only spans the second side).
export function gridLines(n: number, rows = false, ratio?: { x?: number; y?: number }): GridLine[] {
  const { x, y } = gridRatio(ratio);
  if (n <= 1) return [];
  if (n === 2) return [rows ? { axis: "y", x: 0, y, len: 1 } : { axis: "x", x, y: 0, len: 1 }];
  if (n === 3)
    return rows
      ? [{ axis: "y", x: 0, y, len: 1 }, { axis: "x", x, y, len: 1 - y }]
      : [{ axis: "x", x, y: 0, len: 1 }, { axis: "y", x, y, len: 1 - x }];
  return [{ axis: "x", x, y: 0, len: 1 }, { axis: "y", x: 0, y, len: 1 }];
}

/// Drop result of dragging helper `id` into slot `at` (0-based); null = refused (full, or not this owner's helper).
export function gridInsert(owner: NestedTab, tabs: NestedTab[], id: string, at: number): string[] | null {
  if (id !== owner.id && !tabs.some((t) => t.id === id && t.parent === owner.id)) return null;
  const cur = cleanGrid(owner, tabs) ?? [owner.id];
  if (cur.includes(id)) return cur;
  if (cur.length >= GRID_MAX) return null;
  const next = [...cur];
  next.splice(Math.min(Math.max(at, 0), next.length), 0, id);
  return next;
}

/// Drag a slot onto another: swap (kind "swap") or move to that position (chip strip reorder).
export function gridMove(grid: string[], from: number, to: number, swap: boolean): string[] {
  if (from === to || from < 0 || to < 0 || from >= grid.length || to >= grid.length) return grid;
  const next = [...grid];
  if (swap) [next[from], next[to]] = [next[to], next[from]];
  else next.splice(to, 0, next.splice(from, 1)[0]);
  return next;
}

/// FR-101 item 1 (TECH 29, Orca pattern): a tab split by hand lists its agents as rows under the title. Shells running
/// something (a command, a password prompt) keep a row too; idle shells fold into "+N shell". A split of shells only (⌘D on a
/// plain terminal) has nothing to fold into, so every pane gets its row. `null` = a single pane, which stays one row.
export function splitRows(panes: number[], agent: (p: number) => boolean, busy: (p: number) => boolean): { rows: number[]; folded: number[] } | null {
  if (panes.length < 2) return null;
  if (!panes.some(agent)) return { rows: panes, folded: [] };
  const rows = panes.filter((p) => agent(p) || busy(p));
  return { rows, folded: panes.filter((p) => !rows.includes(p)) };
}
