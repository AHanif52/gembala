// FR-119: types and pure parts shared by the page and Sidebar.svelte (TECH 70.3).
import type { Node } from "./layout.ts";

export type Tab = { id: string; title: string; tree: Node; focus: number; color?: string; parent?: string; opener?: number; helpersOpen?: boolean; shellsOpen?: boolean; grid?: string[]; gridRows?: boolean; gridRatio?: { x: number; y: number } };
export type Ws = { id: string; name: string; root: string; tabs: Tab[]; collapsed?: boolean; accounts?: Record<string, string>; color?: string | null; brief?: string; host?: string }; // FR-61: default account per agent; FR-44: block color; FR-13: brief; FR-114: on an SSH host

export const AGENTS = ["claude", "codex", "opencode", "omp", "commandcode", "gemini", "agy"];
/// FR-52: mark per agent (not a brand logo), color close to the agent's signature color
export const GLYPH: Record<string, string> = { claude: "✳", omp: "π", codex: "◎", opencode: "◇", gemini: "✦", commandcode: "⌘", agy: "▲" };
