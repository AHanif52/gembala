// FR-119 item 5: the Settings menu in four groups, and what its search box finds. Section names are also the config
// parts and the `start` values other screens pass, so they stay as they were.
import type { IconName } from "./Icon.svelte";

export const SECTIONS = ["umum", "apps", "tampilan", "pintasan", "toolbar", "agent", "harness", "keamanan", "telegram", "mobile", "tailscale", "host", "proses", "diagnostik"] as const;
export type Section = (typeof SECTIONS)[number];

export const GROUPS: { id: string; items: [Section, IconName][] }[] = [
  { id: "app", items: [["umum", "sliders"], ["apps", "columns"], ["tampilan", "palette"], ["pintasan", "keyboard"], ["toolbar", "bar"]] },
  { id: "agent", items: [["agent", "bot"], ["harness", "workflow"], ["keamanan", "shield"]] },
  { id: "link", items: [["telegram", "send"], ["mobile", "phone"], ["tailscale", "grid"], ["host", "server"]] },
  { id: "system", items: [["proses", "cpu"], ["diagnostik", "pulse"]] },
];
/// FR-97: the machine-room pages stay out of Simple mode
export const FULL_ONLY: Section[] = ["proses", "diagnostik"];

/// i18n key of each setting's label, by the page it is on ("section" or "section/page"); a label is also the control's aria-label
export const INDEX: Record<string, string[]> = {
  umum: ["set.general.mode", "set.general.language", "set.general.blocked", "set.general.doneAria", "set.general.long", "set.general.soundAria", "set.awake.on", "set.general.quitAll"],
  "umum/more": ["set.general.nPermission", "set.general.nAnswer", "set.general.nPassword", "set.general.nApprove", "set.general.nFailed", "set.general.nLimit", "set.kabar.long", "set.general.soundDoneAria", "set.general.permissionBar", "set.general.helperIdle", "set.general.hints", "rep.setting"],
  apps: ["set.apps.chat", "set.apps.terminal", "set.apps.notif"],
  tampilan: ["set.look.theme", "set.look.fontAria", "set.look.sizeAria", "set.look.lineHeight", "set.look.cursor", "set.look.blink", "set.look.preview", "set.look.editor", "set.look.timeline"],
  "tampilan/more": ["set.look.meta", "set.look.scrollback", "set.look.reader", "set.look.codex", "set.look.ccStructured", "set.look.agyStructured", "set.look.ompStructured"],
  pintasan: ["set.nav.pintasan"],
  toolbar: ["set.nav.toolbar"],
  agent: ["set.agent.installedH", "set.prof.title"],
  "agent/akun": ["set.acc.title"],
  "agent/addon": ["set.addon.plugins", "set.addon.mcp", "set.addon.tokens"],
  harness: ["hn.set.recipes", "hn.set.planGate", "hn.set.rounds", "hn.set.total", "hn.set.nGate", "hn.set.nDone"],
  "harness/more": ["hn.set.fallback", "hn.set.saver", "hn.set.nBlocked"],
  keamanan: ["set.sec.panic", "set.sec.order", "set.sec.peek", "set.sec.brake", "set.sec.log"],
  "keamanan/more": ["set.sec.net", "set.sec.stamp", "set.sec.door"],
  telegram: ["set.nav.telegram", "set.tg.away", "set.tg.snipOn", "set.tg.skip"],
  mobile: ["set.mob.on"],
  tailscale: ["set.ts.guard"],
  host: ["set.host.title", "set.host.autostart"],
  proses: ["set.proc.panes", "set.general.stop"],
  diagnostik: ["set.upd.auto", "set.diag.agents", "set.diag.reset"],
  "diagnostik/more": ["set.diag.releasePage", "set.diag.lan", "set.diag.cfgFile"],
};

/// TECH 76.13 (FR-119 item 18): the RAM bar in Settings › Processes. At most 5 panes get a stretch of their own, and
/// only those holding at least 5% of the total; every other pane goes into one "rest" (left out when empty); Gembala's
/// own processes come last. The stretches always add up to the total shown above the bar.
export type RamIn = { name: string; rss: number; cpu: number };
export type RamPart = { kind: "pane" | "rest" | "self"; name: string; rss: number; cpu: number; names: string[] };
export function ramParts(panes: RamIn[], self: { rss: number; cpu: number }): RamPart[] {
  const total = panes.reduce((s, p) => s + p.rss, 0) + self.rss;
  const top = [...panes].sort((a, b) => b.rss - a.rss).filter((p) => p.rss * 20 >= total).slice(0, 5);
  const rest = panes.filter((p) => !top.includes(p));
  const sum = (k: "rss" | "cpu") => rest.reduce((s, p) => s + p[k], 0);
  return [
    ...top.map((p) => ({ kind: "pane" as const, name: p.name, rss: p.rss, cpu: p.cpu, names: [p.name] })),
    ...(rest.length ? [{ kind: "rest" as const, name: "", rss: sum("rss"), cpu: sum("cpu"), names: rest.map((p) => p.name) }] : []),
    { kind: "self" as const, name: "", rss: self.rss, cpu: self.cpu, names: [] },
  ];
}
/// A pane keeps its colour slot while the page is open, so a refresh that reorders the panes doesn't repaint them.
/// `held` is changed in place: a pane new to the bar takes the first slot no shown pane holds.
export function ramHues(held: Map<string, number>, names: string[], slots = 5): number[] {
  const used = new Set<number>();
  const kept = names.map((n) => {
    const i = held.get(n);
    if (i === undefined || used.has(i)) return undefined; // a pane that left and came back may find its slot taken
    used.add(i);
    return i;
  });
  return names.map((n, at) => {
    let i = kept[at];
    if (i === undefined) {
      i = [...Array(slots).keys()].find((k) => !used.has(k)) ?? 0;
      used.add(i);
      held.set(n, i);
    }
    return i;
  });
}

/// settings whose label, or page name, has every typed word
export function find(q: string, text: (key: string, fallback: string) => string, simple: boolean): { sec: Section; sub: string; label: string; page: string }[] {
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  return Object.entries(INDEX).flatMap(([at, keys]) => {
    const [sec, sub = ""] = at.split("/") as [Section, string?];
    if (simple && FULL_ONLY.includes(sec)) return [];
    const page = text(`set.nav.${sec}`, sec);
    return keys.map((k) => ({ sec, sub, page, label: text(k, k) })).filter((x) => words.every((w) => `${x.label} ${page}`.toLowerCase().includes(w)));
  });
}
