// FR-114 / SEC-44: pure host-check, pairing flow, and SSH host helpers.
import { newer } from "./update.ts";

export type HostCheck = {
  ssh: boolean;
  gembala: string;
  version: string;
  linger: "yes" | "no" | "unknown";
  os: string;
  arch?: string;
  install?: string; // "" = this app can put its own version there, else the reason's error code (hostbin.rs)
};

/// one pane running on a host, for the update dialog
export type HostPane = { pane: number; title: string; name: string; status?: string; busy?: string | null; what?: string };
export type SshHost = { name: string; user: string; addr: string; via: string };
export const sshTarget = (h: SshHost) => (h.addr || h.user ? `${h.user ? `${h.user}@` : ""}${h.addr || h.name}` : "");

/// What the install card copies for someone who would rather do it: the same release file, unpacked over there.
export const installCmd = (name: string, ver: string) =>
  `ssh ${name} 'mkdir -p ~/.local/bin && curl -fsSL https://github.com/AHanif52/gembala/releases/download/v${ver}/gembala-${ver}-linux-$(uname -m).tar.gz | tar -xz -C ~/.local/bin gembala'`;

/// FR-114 (TECH 62.7): every agent on the host is between turns and no shell runs a command: an update cuts nothing off.
export const hostQuiet = (infos: ({ status?: string; busy?: string | null } | null)[]): boolean =>
  infos.every((i) => !!i && (i.status === "idle" || i.status === "done" || (!i.status && !i.busy)));

export type HostItem = {
  name: string;
  bin: string;
  state: "ok" | "lost" | "login" | "outdated" | "newer" | "connecting" | "off"; // login = lost because ssh needs a person
  label?: string;
};

export type PairEntry = { id: string; name: string; since: number };
export type PairList = { active: PairEntry[]; pending: PairEntry[]; fp: string };

/// FR-127: `gembala` in a terminal on the host. `size` = the pane has that terminal's size (nobody typed in the app since).
export type ConsoleSession = { id: number; from: string; since: number; pane: number | null; size: { rows: number; cols: number } | null };
export type Consoles = { on: boolean; fp: string; locked: boolean; sessions: ConsoleSession[] };

/// The host's reply is untrusted; `null` = a host older than FR-127.
export function cleanConsoles(v: any): Consoles | null {
  if (!v || typeof v.on !== "boolean") return null;
  const dim = (n: unknown) => Number.isInteger(n) && (n as number) > 0 && (n as number) <= 1000;
  const sessions = (Array.isArray(v.sessions) ? v.sessions : [])
    .filter((s: any) => s && Number.isInteger(s.id))
    .map((s: any) => ({
      id: s.id,
      from: typeof s.from === "string" ? s.from.slice(0, 64) : "",
      since: typeof s.since === "number" ? s.since : 0,
      pane: Number.isInteger(s.pane) ? s.pane : null,
      size: s.size && dim(s.size.rows) && dim(s.size.cols) ? { rows: s.size.rows, cols: s.size.cols } : null,
    }));
  return { on: v.on, fp: typeof v.fp === "string" ? v.fp : "", locked: v.locked === true, sessions };
}

export type StepId = "ssh" | "gembala" | "linger" | "pair";
export type StepState = "idle" | "busy" | "ok" | "warn" | "fail";
export type StepRow = { id: StepId; state: StepState; detail: string };

export type CardKind =
  | "none"
  | "ssh_interactive"
  | "ssh_error"
  | "install"
  | "outdated"
  | "linger"
  | "pair_pending"
  | "pair_error"
  | "paired";

export type HostFlowInput = {
  name: string;
  appVer: string;
  checking?: boolean;
  pairing?: boolean;
  check?: HostCheck | null;
  checkError?: string;
  pairStatus?: "paired" | "pending" | null;
  pairError?: string;
};

export type HostFlowView = {
  steps: StepRow[];
  card: CardKind;
  detail: string;
  canAdd: boolean;
  canRetry: boolean;
  bin: string;
  remoteVer: string;
  os: string;
  terminalCmd?: string;
};

export const LINGER_CMD = "loginctl enable-linger";

export function hostNameOk(name: string): boolean {
  const s = name.trim();
  return s.length > 0 && s !== "local" && !s.startsWith("-") && !/[\s\x00-\x1f\x7f]/.test(s);
}

export function parseHostVersion(raw: string): string {
  const m = /(?:^|[\sv])(\d+(?:\.\d+)+)\b/i.exec(raw);
  return m ? m[1] : "";
}

export function needsInteractiveSsh(stderr: string): boolean {
  return /host key verification failed|permission denied|batchmode|authenticity of host|passphrase|enter password/i.test(stderr);
}

export function shortFp(fp: string): string {
  return fp.trim().slice(0, 8);
}

function firstLine(text: string): string {
  return (
    text
      .split(/\r?\n/)
      .map((l) => l.trim())
      .find(Boolean) ?? ""
  );
}

export function evaluateHostFlow(input: HostFlowInput): HostFlowView {
  const name = input.name.trim();
  const check = input.check ?? null;
  const bin = check?.gembala?.trim() || "gembala";
  const remoteVer = parseHostVersion(check?.version ?? "");
  const os = check?.os?.trim() ?? "";

  const make = (
    steps: StepRow[],
    card: CardKind,
    extra: Partial<Pick<HostFlowView, "detail" | "canAdd" | "canRetry" | "terminalCmd">> = {},
  ): HostFlowView => ({
    steps,
    card,
    detail: extra.detail ?? "",
    canAdd: extra.canAdd ?? false,
    canRetry: extra.canRetry ?? false,
    bin,
    remoteVer,
    os,
    terminalCmd: extra.terminalCmd,
  });

  if (input.checking) {
    return make(
      [
        { id: "ssh", state: "busy", detail: "" },
        { id: "gembala", state: "idle", detail: "" },
        { id: "linger", state: "idle", detail: "" },
        { id: "pair", state: "idle", detail: "" },
      ],
      "none",
    );
  }

  if (input.checkError) {
    const interactive = needsInteractiveSsh(input.checkError);
    return make(
      [
        { id: "ssh", state: "fail", detail: firstLine(input.checkError) },
        { id: "gembala", state: "idle", detail: "" },
        { id: "linger", state: "idle", detail: "" },
        { id: "pair", state: "idle", detail: "" },
      ],
      interactive ? "ssh_interactive" : "ssh_error",
      {
        detail: input.checkError,
        canRetry: true,
        terminalCmd: interactive && name ? `ssh ${name} true` : undefined,
      },
    );
  }

  if (!check) {
    return make(
      [
        { id: "ssh", state: "idle", detail: "" },
        { id: "gembala", state: "idle", detail: "" },
        { id: "linger", state: "idle", detail: "" },
        { id: "pair", state: "idle", detail: "" },
      ],
      "none",
    );
  }

  if (!check.gembala.trim()) {
    return make(
      [
        { id: "ssh", state: "ok", detail: "" },
        { id: "gembala", state: "fail", detail: "command not found" },
        { id: "linger", state: "idle", detail: "" },
        { id: "pair", state: "idle", detail: "" },
      ],
      "install",
      { canRetry: true },
    );
  }

  if ((remoteVer && newer(input.appVer, remoteVer)) || input.pairError === "host_outdated") {
    return make(
      [
        { id: "ssh", state: "ok", detail: "" },
        { id: "gembala", state: "fail", detail: remoteVer || "host_outdated" },
        { id: "linger", state: "idle", detail: "" },
        { id: "pair", state: "idle", detail: "" },
      ],
      "outdated",
      { canRetry: true },
    );
  }

  const gembalaDetail = [remoteVer, os].filter(Boolean).join(" · ");
  const lingerRow: StepRow = {
    id: "linger",
    state: check.linger === "no" ? "warn" : "ok",
    detail: check.linger === "unknown" ? "" : check.linger,
  };
  const lingerWarn = check.linger === "no";

  if (input.pairing) {
    return make(
      [
        { id: "ssh", state: "ok", detail: "" },
        { id: "gembala", state: "ok", detail: gembalaDetail },
        lingerRow,
        { id: "pair", state: "busy", detail: "" },
      ],
      lingerWarn ? "linger" : "none",
    );
  }

  if (input.pairError) {
    return make(
      [
        { id: "ssh", state: "ok", detail: "" },
        { id: "gembala", state: "ok", detail: gembalaDetail },
        lingerRow,
        { id: "pair", state: "fail", detail: firstLine(input.pairError) },
      ],
      "pair_error",
      { detail: input.pairError, canRetry: true },
    );
  }

  if (input.pairStatus === "pending") {
    return make(
      [
        { id: "ssh", state: "ok", detail: "" },
        { id: "gembala", state: "ok", detail: gembalaDetail },
        lingerRow,
        { id: "pair", state: "warn", detail: "pending" },
      ],
      "pair_pending",
      { canRetry: true },
    );
  }

  if (input.pairStatus === "paired") {
    return make(
      [
        { id: "ssh", state: "ok", detail: "" },
        { id: "gembala", state: "ok", detail: gembalaDetail },
        lingerRow,
        { id: "pair", state: "ok", detail: "" },
      ],
      lingerWarn ? "linger" : "paired",
      { canAdd: true },
    );
  }

  return make(
    [
      { id: "ssh", state: "ok", detail: "" },
      { id: "gembala", state: "ok", detail: gembalaDetail },
      lingerRow,
      { id: "pair", state: "idle", detail: "" },
    ],
    lingerWarn ? "linger" : "none",
  );
}

/// FR-125: `host.stats` of a connected host, sizes in bytes. A host older than this method has none.
export type HostStats = { ram: { total: number; available: number }; agents: { suggested: number; max: number }; asleep: number; idle_sleep?: number; disk?: { total: number; available: number } | null; panes: { pane: number; rss: number }[] };

/// Program size in MB per agent (measured 31 Dec 2026). An installer keeps the old version beside the new one, and 1 GB
/// stays free: TECH 69.10. Unknown = 300.
const AGENT_MB: Record<string, number> = { claude: 317, codex: 291, omp: 212, opencode: 172, commandcode: 261 };
export const agentFits = (agent: string, disk?: { available: number } | null): boolean =>
  !disk || disk.available >= ((AGENT_MB[agent] ?? 300) * 2 + 1024) * 1024 ** 2;
export const agentMb = (agent: string) => AGENT_MB[agent] ?? 300;

/// Under this much free disk a host starts no agent (hoststats.rs)
export const DISK_LOW = 500 * 1024 ** 2;
export const gb = (bytes: number): string => ((n) => (n < 10 ? n.toFixed(1) : String(Math.round(n))))(bytes / 1024 ** 3);

/// "0.6 of 1 GB": one decimal under 10 GB, none above; the total is rounded up to what the plan is sold as (953 MB = 1 GB).
export function ramLine(s: Pick<HostStats, "ram">): { used: string; total: string } {
  const gb = (n: number) => n / 1024 ** 3;
  const total = Math.max(1, Math.round(gb(s.ram.total)));
  const used = Math.max(0, gb(s.ram.total - s.ram.available));
  return { used: used < 10 ? used.toFixed(1) : String(Math.round(used)), total: String(total) };
}

/// FR-124 (3), pen 148 (TECH 74.6): a machine in the user's tailnet, as `tailscale.check` lists it
export type TsPeer = { name: string; os: string; ip: string | null; online: boolean; seen?: string | null; dns?: string | null };

/// the ssh user typed under "Masuk sebagai": empty = ssh's own default
export const tsUserOk = (u: string) => u === "" || (!u.startsWith("-") && !/[\s@\x00-\x1f\x7f]/.test(u));

/// ssh goes to the tailnet IP: it answers without MagicDNS
export const tsTarget = (ip: string, user: string) => (user ? `${user}@${ip}` : ip);

/// tailnet machines not added yet; only Linux online can be picked (host daemon is Linux only, FR-125).
/// `known` = added hosts plus the HostName of added ssh aliases: a peer matches by IP, MagicDNS name or short name.
export function tsRows(peers: TsPeer[], known: string[]) {
  const have = new Set(known.map((k) => k.split("@").pop()!.toLowerCase()));
  const added = (p: TsPeer) => [p.ip, p.dns, p.dns?.split(".")[0], p.name].some((a) => a && have.has(a.toLowerCase()));
  return peers.filter((p) => p.ip && !added(p)).map((p) => ({ ...p, linux: p.os === "linux", pick: p.os === "linux" && p.online }));
}

/// TECH 79.4: which side is behind. The protocol still matches = the host works, a newer one only gets a mark
/// (`newer_ok`). `version_mismatch` with a newer host = this app needs the update (`newer`), not the machine.
export type HostSide = "same" | "newer_ok" | "newer" | "outdated";
export function hostSide(remoteVer: string, appVer: string, mismatch: boolean): HostSide {
  const ahead = newer(remoteVer, appVer);
  if (mismatch) return ahead ? "newer" : "outdated";
  return ahead ? "newer_ok" : "same";
}

/// TECH 79.1: one machine in the quit dialog. `lost` = no checkbox: what runs there can't be stopped from here.
export type QuitRow = { key: string; label: string; lost: boolean; panes: number[]; busy: number };
export const QUIT_LOCAL = "local";

/// What is checked when the dialog opens. No remembered choice = this Mac only. A host the record doesn't name (a new
/// one) is never checked, and neither is a lost one. layout.json is untrusted: anything but a list of strings = no record.
export function quitChecked(rows: QuitRow[], saved: unknown): Record<string, boolean> {
  const list = Array.isArray(saved) && saved.every((x) => typeof x === "string") ? (saved as string[]) : [QUIT_LOCAL];
  return Object.fromEntries(rows.map((r) => [r.key, !r.lost && list.includes(r.key)]));
}

/// the panes the button stops: checked machines only
export const quitPanes = (rows: QuitRow[], checked: Record<string, boolean>) => rows.filter((r) => !r.lost && checked[r.key]).flatMap((r) => r.panes);

/// what goes into `quit_hosts`; lost machines keep what was remembered for them
export const quitSave = (rows: QuitRow[], checked: Record<string, boolean>, saved: unknown) => [
  ...rows.filter((r) => !r.lost && checked[r.key]).map((r) => r.key),
  ...(Array.isArray(saved) ? saved.filter((x): x is string => typeof x === "string" && rows.some((r) => r.lost && r.key === x)) : []),
];
