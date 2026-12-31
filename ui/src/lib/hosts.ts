// FR-114 / SEC-44: pure host-check, pairing flow, and SSH host helpers.
import { newer } from "./update.ts";

export type HostCheck = {
  ssh: boolean;
  gembala: string;
  version: string;
  linger: "yes" | "no" | "unknown";
  os: string;
};

export type HostItem = {
  name: string;
  bin: string;
  state: "ok" | "lost" | "outdated" | "connecting";
};

export type PairEntry = { id: string; name: string; since: number };
export type PairList = { active: PairEntry[]; pending: PairEntry[]; fp: string };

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
export type HostStats = { ram: { total: number; available: number }; agents: { suggested: number; max: number }; asleep: number; panes: { pane: number; rss: number }[] };

/// "0.6 of 1 GB": one decimal under 10 GB, none above; the total is rounded up to what the plan is sold as (953 MB = 1 GB).
export function ramLine(s: Pick<HostStats, "ram">): { used: string; total: string } {
  const gb = (n: number) => n / 1024 ** 3;
  const total = Math.max(1, Math.round(gb(s.ram.total)));
  const used = Math.max(0, gb(s.ram.total - s.ram.available));
  return { used: used < 10 ? used.toFixed(1) : String(Math.round(used)), total: String(total) };
}
