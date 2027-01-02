// FR-119 item 3 (TECH 70.2): CPU and memory of a machine, its panes and Gembala itself, from two `host.stats` answers.

/// One `host.stats`. CPU numbers are counters since the start; a daemon older than them leaves them out.
export type Stats = {
  ram: { total: number; available: number };
  cpu?: { busy: number; total: number } | null;
  cores?: number;
  at?: number;
  daemon?: { rss: number; cpu_ms: number };
  panes: { pane: number; rss: number; cpu_ms?: number }[];
  ports?: Port[] | null; // a daemon older than FR-134 has none
};
/// FR-134: a TCP port a pane's process listens on; `open` = reachable from the network too
export type Port = { pane: number; pid: number; name: string; port: number; open: boolean };
/// The ports of one pane for its chip: "5173", "5173 +2", or "" for none
export function portText(ports: Port[]): string {
  const n = [...new Set(ports.map((p) => p.port))].sort((a, b) => a - b);
  return n.length ? `${n[0]}${n.length > 1 ? ` +${n.length - 1}` : ""}` : "";
}
/// CPU in percent of the whole machine; null = not known yet (one answer isn't enough)
export type Use = { cpu: number | null; rss: number };
export type Load = { cpu: number | null; used: number; total: number; panes: Record<number, Use>; daemon: Use };

const pct = (part: number, whole: number) => (whole > 0 ? Math.min(100, Math.max(0, (part / whole) * 100)) : null);

export function loadOf(prev: Stats | null, cur: Stats): Load {
  // a daemon that restarted in between counts from zero again
  const ms = prev?.at != null && cur.at != null && cur.at > prev.at ? (cur.at - prev.at) * (cur.cores ?? 1) : 0;
  const share = (now?: number, before?: number) => (now === undefined || before === undefined ? null : pct(now - before, ms));
  const old = new Map(prev?.panes.map((p) => [p.pane, p.cpu_ms]));
  return {
    cpu: prev?.cpu && cur.cpu && ms ? pct(cur.cpu.busy - prev.cpu.busy, cur.cpu.total - prev.cpu.total) : null,
    used: Math.max(0, cur.ram.total - cur.ram.available),
    total: cur.ram.total,
    panes: Object.fromEntries(cur.panes.map((p) => [p.pane, { rss: p.rss, cpu: share(p.cpu_ms, old.get(p.pane)) }])),
    daemon: { rss: cur.daemon?.rss ?? 0, cpu: share(cur.daemon?.cpu_ms, prev?.daemon?.cpu_ms) },
  };
}

export const sum = (uses: Use[]): Use => ({
  rss: uses.reduce((a, u) => a + u.rss, 0),
  cpu: uses.length && uses.every((u) => u.cpu === null) ? null : uses.reduce((a, u) => a + (u.cpu ?? 0), 0),
});

/// What is left once the panes and Gembala are taken off the machine's own numbers: one row, no names. Shared memory is
/// counted in every process that maps it, so the parts can add up to more than the whole; never below zero.
export const others = (l: Load, known: Use[]): Use => {
  const k = sum(known);
  return { rss: Math.max(0, l.used - k.rss), cpu: l.cpu === null ? null : Math.max(0, l.cpu - (k.cpu ?? 0)) };
};

/// "0,7 GB", "11,2 GB": one decimal, in the UI language
export const gb = (bytes: number, lang: string) => `${(bytes / 1024 ** 3).toLocaleString(lang, { minimumFractionDigits: 1, maximumFractionDigits: 1 })} GB`;
/// a machine's size as it is sold: 953 MB is 1 GB
export const gbWhole = (bytes: number) => `${Math.max(1, Math.round(bytes / 1024 ** 3))} GB`;
