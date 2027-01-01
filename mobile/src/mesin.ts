// Pen 150 and 167 (TECH 74.8): what a machine carries, from two `stats` answers. The sums are the app's own (load.ts).
import { loadOf, others, sum, type Load, type Stats } from "../../ui/src/lib/load.ts";

/// `uptime` = seconds since the machine booted; a daemon older than it leaves it out
export type MachineStats = Stats & { disk?: { total: number; available: number } | null; asleep?: number; uptime?: number | null };
export { loadOf, type Load };

/// RAM split the way the bar shows it: the agents, Gembala itself, and the rest of the machine
export function parts(l: Load) {
  const agents = sum(Object.values(l.panes));
  const rest = others(l, [agents, l.daemon]);
  return { total: l.total, used: l.used, system: rest.rss, gembala: l.daemon.rss, agents: agents.rss };
}

/// one decimal under 10 GB, none above; a machine's size as it is sold (953 MB = 1 GB)
const num = (n: number, lang: string) => n.toLocaleString(lang, { maximumFractionDigits: n < 10 ? 1 : 0 });
export const gbUsed = (bytes: number, lang: string) => num(bytes / 1024 ** 3, lang);
export const gbTotal = (bytes: number) => String(Math.max(1, Math.round(bytes / 1024 ** 3)));
export const mb = (bytes: number) => Math.round(bytes / 1024 ** 2);

/// how long the machine has been up: minutes, hours, then days
export function upFor(ms: number): { n: number; unit: "m" | "h" | "d" } {
  const m = Math.floor(ms / 60000);
  return m < 60 ? { n: m, unit: "m" } : m < 1440 ? { n: Math.floor(m / 60), unit: "h" } : { n: Math.floor(m / 1440), unit: "d" };
}
