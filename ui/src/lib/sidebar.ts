// FR-119: types and pure parts shared by the page and Sidebar.svelte (TECH 70.3).
import { panes, type Node } from "./layout.ts";

export type Tab = { id: string; title: string; tree: Node; focus: number; color?: string; parent?: string; opener?: number; helpersOpen?: boolean; shellsOpen?: boolean; grid?: string[]; gridRows?: boolean; gridRatio?: { x: number; y: number } };
export type Ws = { id: string; name: string; root: string; tabs: Tab[]; collapsed?: boolean; accounts?: Record<string, string>; color?: string | null; brief?: string; host?: string }; // FR-61: default account per agent; FR-44: block color; FR-13: brief; FR-114: on an SSH host

export const AGENTS = ["claude", "codex", "opencode", "omp", "commandcode", "gemini", "agy"];
/// FR-52: mark per agent (not a brand logo), color close to the agent's signature color
export const GLYPH: Record<string, string> = { claude: "✳", omp: "π", codex: "◎", opencode: "◇", gemini: "✦", commandcode: "⌘", agy: "▲" };

/// What a pane is doing, in the order the head of the sidebar draws it. `stuck` = the agent hit its limit, `cut` = its host
/// can't be reached (the pane itself may still run there).
export const STATES = ["need", "approve", "work", "done", "stuck", "idle", "cut"] as const;
export type PaneState = (typeof STATES)[number];
export function paneState(p: { status: string; limit: boolean; cut: boolean }): PaneState {
  if (p.cut) return "cut";
  if (p.status === "blocked") return "need";
  if (p.status === "approve") return "approve";
  if (p.limit) return "stuck";
  return p.status === "working" ? "work" : p.status === "done" ? "done" : "idle";
}
/// The head of the sidebar: one bar per pane and one number per word. `need` and `approve` are both "needs you"; words
/// with zero panes are left out.
export function statusCounts(states: PaneState[]): { bars: PaneState[]; counts: { word: Exclude<PaneState, "approve">; n: number }[] } {
  const bars = [...states].sort((a, b) => STATES.indexOf(a) - STATES.indexOf(b));
  const counts = (["need", "work", "done", "stuck", "idle", "cut"] as const)
    .map((word) => ({ word, n: states.filter((s) => s === word || (word === "need" && s === "approve")).length }))
    .filter((c) => c.n > 0);
  return { bars, counts };
}

/// Two letters for a name on the folded rail ("Issue Prod" IP, "gembala" GE); a short all-caps name stays whole ("BRD").
export function initials(name: string): string {
  const words = name.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  if (words.length > 1) return ([...words[0]][0] + [...words[1]][0]).toUpperCase();
  const w = words[0] ?? "";
  return (w.length <= 3 && w === w.toUpperCase() ? w : [...w].slice(0, 2).join("")).toUpperCase();
}

/// The harness row: which stage it is at (1-based) and one mark per stage.
export function stageBar(run: { state: string; current: number | null; gate: number | null; steps: unknown[] }): { at: number; marks: ("done" | "now" | "todo")[] } {
  const all = run.state === "done";
  const now = all ? run.steps.length - 1 : Math.max(0, run.gate ?? run.current ?? 0);
  return { at: now + 1, marks: run.steps.map((_, i) => (all || i < now ? "done" : i === now ? "now" : "todo")) };
}

/// Gembala Chat (user's decision 1 Jan 2027): the sidebar lists agents only. A tab stays when one of its panes is an
/// agent (`agent` also answers for a pane that ran one while Chat had it on screen), or when it owns a helper that is.
/// The layout itself is unchanged: only what is shown.
export function agentTabs<T extends { id: string; parent?: string; tree: Node }>(tabs: T[], agent: (pane: number) => boolean): T[] {
  const has = (t: T) => panes(t.tree).some(agent);
  return tabs.filter((t) => has(t) || (!t.parent && tabs.some((k) => k.parent === t.id && has(k))));
}
