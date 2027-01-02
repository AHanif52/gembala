// FR-114: panes on SSH hosts. The Tauri side gives a host pane the id slot × SLOT + its id on the host (lib.rs), so
// the page keeps one numeric pane id space; this file holds the pure parts the page and its tests share.

export const SLOT = 1_000_000;

/// A host as saved in layout.json: ssh name (alias or user@host), gembala path there when not on PATH, id slot.
/// `label` = the name shown (the ssh name stays the address), `off` = kept but not connected; its panes go on over there.
export type Host = { name: string; bin?: string; slot: number; label?: string; off?: boolean };
export type HostState = "connecting" | "ok" | "lost" | "outdated" | "newer" | "off" | "locked"; // newer = TECH 79.4, this app is the old side; locked = SEC-44 refused Keychain read
export const hostLabel = (h: Host) => h.label || h.name;
export const cleanLabel = (s: unknown) => (typeof s === "string" ? s.replace(/\p{Cc}/gu, " ").trim().slice(0, 40) : "");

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
    const label = cleanLabel(h.label);
    out.push({ name: h.name, slot: h.slot, ...(binOk(h.bin) ? { bin: h.bin } : {}), ...(label && label !== h.name ? { label } : {}), ...(h.off === true ? { off: true } : {}) });
  }
  return out;
}

/// Seconds before reconnect try `n` (0 = first): 5, 10, 20, 40, then every 60.
export const retryIn = (n: number) => Math.min(60, 5 * 2 ** Math.max(0, n));

/// FR-125: a pane the host still knows about after its daemon went away (`host.panes`). `keputus` = its agent was
/// in the middle of a turn.
export type Sleeper = { key: string; state: "tidur" | "keputus"; name: string; agent: string; profile: string; cwd: string | null; session?: string; since: number };

/// The host's reply is untrusted like any other: wrong shapes are dropped, the rest is used.
export function cleanSleepers(v: unknown): Sleeper[] {
  const out: Sleeper[] = [];
  for (const r of Array.isArray(v) ? v : []) {
    if (!r || typeof r.key !== "string" || !/^[0-9a-f]{16}$/.test(r.key) || out.some((x) => x.key === r.key)) continue;
    const str = (x: unknown) => (typeof x === "string" ? x : "");
    out.push({
      key: r.key,
      state: r.state === "keputus" ? "keputus" : "tidur",
      name: str(r.name),
      agent: str(r.agent) || "shell",
      profile: str(r.born?.profile) || "shell",
      cwd: str(r.cwd) || null,
      since: typeof r.since === "number" ? r.since : 0, // unix seconds
      ...(str(r.session) ? { session: r.session } : {}),
    });
  }
  return out;
}

/// After (re)connecting to a host. `mine` = this window's panes on it with their history key, `alive` = what the host
/// runs now. A pane the host no longer runs stays as a sleeping tab when the host still knows its key (`keep`), and
/// closes otherwise (`gone`). A sleeper no tab shows gets an id of its own (`extra`): counted down from the top of the
/// host's slot, where the host's own pane ids never reach.
export function placeSleepers(slot: number, mine: { pane: number; hist?: string }[], alive: number[], sleepers: Sleeper[]) {
  const keep: { pane: number; rec: Sleeper }[] = [];
  const gone: number[] = [];
  const left = new Map(sleepers.map((s) => [s.key, s]));
  for (const m of mine) {
    if (alive.includes(m.pane)) continue;
    const rec = m.hist ? left.get(m.hist) : undefined;
    if (!rec) gone.push(m.pane);
    else left.delete(rec.key), keep.push({ pane: m.pane, rec });
  }
  let id = (slot + 1) * SLOT - 1;
  const used = new Set(mine.map((m) => m.pane));
  const extra = [...left.values()].map((rec) => {
    while (used.has(id)) id--;
    used.add(id);
    return { pane: id, rec };
  });
  return { keep, gone, extra };
}
