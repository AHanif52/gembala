// FR-114: panes on SSH hosts. The Tauri side gives a host pane the id slot × SLOT + its id on the host (lib.rs), so
// the page keeps one numeric pane id space; this file holds the pure parts the page and its tests share.

export const SLOT = 1_000_000;

/// A host as saved in layout.json: ssh name (alias or user@host), gembala path there when not on PATH, id slot.
export type Host = { name: string; bin?: string; slot: number };
export type HostState = "connecting" | "ok" | "lost" | "outdated";
export type HostTry = { n: number; at: number; why: string };

export const slotOf = (pane: number) => (pane >= SLOT ? Math.floor(pane / SLOT) : 0);
export const nextSlot = (hosts: Host[]) => Math.max(0, ...hosts.map((h) => h.slot)) + 1;

/// Same rule as `host_name_ok` (daemon.rs): never an ssh option, no spaces or control characters.
export const hostNameOk = (s: string) => !!s && s !== "local" && !s.startsWith("-") && !/[\s\p{Cc}]/u.test(s);
const binOk = (s: unknown): s is string => typeof s === "string" && s.startsWith("/") && !/[\s\p{Cc}]/u.test(s);

/// layout.json is untrusted: bad names, bad paths, and repeated names or slots are dropped.
export function cleanHosts(v: unknown): Host[] {
  const out: Host[] = [];
  for (const h of Array.isArray(v) ? v : []) {
    if (!h || typeof h.name !== "string" || !hostNameOk(h.name) || !Number.isInteger(h.slot) || h.slot < 1 || h.slot >= SLOT) continue;
    if (out.some((x) => x.name === h.name || x.slot === h.slot)) continue;
    out.push(binOk(h.bin) ? { name: h.name, bin: h.bin, slot: h.slot } : { name: h.name, slot: h.slot });
  }
  return out;
}

/// Seconds before reconnect try `n` (0 = first): 5, 10, 20, 40, then every 60.
export const retryIn = (n: number) => Math.min(60, 5 * 2 ** Math.max(0, n));

/// Next reconnect attempt after a failure; `reset` (manual "Connect now") restarts backoff from attempt 0.
export const nextRetry = (prev: HostTry | undefined, now: number, why: string, reset = false): HostTry => {
  const n = reset ? 0 : (prev?.n ?? -1) + 1;
  return { n, at: now + retryIn(n) * 1000, why };
};

/// True while an SSH host is disconnected or reconnecting (its panes still run on the host).
export const isHostCut = (state: HostState | undefined) => state !== "ok" && state !== "outdated";
