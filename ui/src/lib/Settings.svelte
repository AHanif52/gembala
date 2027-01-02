<script lang="ts">
  // Settings (FR-42): the screen and config.toml are equal. Every change is written to the file by the daemon (one writer),
  // then comes back as `config.changed`, so the screen always mirrors the file.
  import { onMount, tick, untrack } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { getVersion } from "@tauri-apps/api/app";
  import { call } from "./daemon";
  import { envRows, envPatch, type EnvRow } from "./env";
  import { pretty, type Account, type Agent, type Config, type Profile, type Ui } from "./config";
  import { newer, type Upd } from "./update";
  import HostTelegram from "./HostTelegram.svelte";
  import { lineDiff } from "./diff";
  import { agentFits, agentMb, DISK_LOW, gb, ramLine, shortFp, type Consoles, type HostItem, type HostStats, type PairList } from "./hosts";
  import RecipeSummary from "./RecipeSummary.svelte";
  import AgentBox from "./AgentBox.svelte";
  import Icon from "./Icon.svelte";
  import { FULL_ONLY, GROUPS as NAV, SECTIONS, find, ramHues, ramParts, type RamPart, type Section } from "./settings";
  import appIcon from "../../src-tauri/icons/128x128.png";
  import PhoneSettings from "./PhoneSettings.svelte";
  import type { AiAsk, AiDraft } from "./harness";
  import { errText, loc, t, tn, tOr } from "./i18n/state.svelte";
  import { combo, isMac, keyText, modLabel, quitKey } from "./keys.svelte";

  let {
    cfg,
    meta,
    onclose,
    onquitall,
    onlogin,
    workspaces = [],
    tg = { state: "off" },
    upd = null,
    drafts = [],
    onai = () => {},
    onbuilder = () => {},
    aiOpen = null,
    onpane = () => {},
    ondraft = () => {},
    start = "umum",
    oninstall = () => {},
    onguide,
    onreport = () => {},
    onresetHints = () => {},
    onwhatsnew = () => {},
    hosts = [],
    onAddHost = () => {},
    onRemoveHost = () => {},
    onReconnect = () => {},
    consoles = {},
    tgHosts = {},
    hostsStart = true,
    onHostsStart = () => {},
    onHostOff = () => {},
    onHostRename = () => {},
    appVer = "",
    hostUpd = {},
    onHostUpdate = () => {},
    onHostLogin = () => {},
    onHostAgent = () => {},
    onHostWaitEnd = () => {},
  }: {
    cfg: Config;
    workspaces?: { id: string; name: string; accounts?: Record<string, string> }[]; // FR-78: MCP and plugins per workspace
    tg?: any; // FR-80: `telegram.status` / `telegram.changed` from the daemon
    upd?: Upd | null; // FR-82: `update.status` / `update.changed`
    drafts?: AiDraft[]; // FR-77 (H5): Atur pakai AI drafts the page started; `ready` = the agent wrote the file
    onai?: (r: AiAsk) => void; // opens the agent tab and sends the brief
    onbuilder?: (id: string, tpl?: string) => void; // 3b: the card builder, an existing recipe or a new one from a template
    aiOpen?: string | null; // palette / section header: open Atur pakai AI right away ("" = recipe, else a settings section)
    onpane?: (pane: number) => void;
    ondraft?: (draft: string) => void; // reviewed (saved or rejected): drop it from the list
    start?: string; // section to open on (the sidebar phone icon opens Telegram)
    meta: Record<number, { name: string; agent: string; profile: string; status?: string }>;
    onclose: () => void;
    onquitall: () => void;
    onlogin: (id: string, name: string) => void; // FR-61: open a pane on that account to log in
    oninstall?: (a: { agent: string; name: string; install: string }) => void; // FR-99 P1: install command typed into a new terminal tab
    onguide?: (agent: string) => (() => void) | undefined; // FR-99 P1: the agent's official guide, when there is one
    onreport?: () => void; // FR-100: open the report dialog
    onresetHints?: () => void; // FR-101: show the one-time helper hint again
    onwhatsnew?: () => void; // FR-103: reopen bundled release notes
    hosts?: HostItem[]; // FR-114: configured remote SSH hosts
    onAddHost?: () => void;
    onRemoveHost?: (name: string) => void;
    onReconnect?: (name: string) => void;
    consoles?: Record<string, Consoles>;
    tgHosts?: Record<string, any>; // `telegram.status` of each host
    hostsStart?: boolean;
    onHostsStart?: (on: boolean) => void;
    onHostOff?: (name: string, off: boolean) => void;
    onHostRename?: (name: string, label: string) => void;
    appVer?: string;
    hostUpd?: Record<string, { state: "wait" | "busy" | "error"; err?: string }>; // FR-114: updating a host's gembala
    onHostUpdate?: (name: string) => void; // opens the update dialog
    onHostLogin?: (name: string) => void;
    onHostAgent?: (host: string, a: { name: string; install: string }) => void; // opens a pane there with the command typed
    onHostWaitEnd?: (name: string) => void;
  } = $props();

  // FR-61: Claude Code accounts (own config folder through CLAUDE_CONFIG_DIR); Utama is always there
  type AccRow = { account: Account & { main?: boolean }; status: { used: boolean; email: string | null } };
  const SHARE_DEFAULT = ["CLAUDE.md", "settings.json", "skills", "commands", "agents", "plugins"];
  let accRows = $state<AccRow[]>([]);
  let shareOpts = $state<string[]>([]);
  let accForm = $state({ name: "", dir: "", share: [...SHARE_DEFAULT], error: "", info: "" });
  let accOpen = $state(false); // form closed; the Utama account is already the default
  let removeAsk = $state("");
  let accErr = $state("");
  const slug = (n: string) => n.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 32);
  async function loadAccounts() {
    const r = await call("account.list", {}).catch(() => null);
    if (r) [accRows, shareOpts, models, efforts] = [r.accounts, r.share, r.models ?? [], r.efforts ?? []];
  }
  // FR-61 (8) variant A: own settings (model, effort), Follow Utama/Own per item, and what always belongs to the account
  let models = $state<string[]>([]);
  let efforts = $state<string[]>([]);
  let accDetail = $state(""); // id of the account whose page is open
  let ownAsk = $state(""); // "<id>:<item>" waiting for the Own confirmation for settings.json/plugins
  // label: set.acc.follow.<key>, keterangan: set.acc.follow.<key>Sub
  const FOLLOW = [
    { key: "global", items: ["CLAUDE.md"] },
    { key: "settings", items: ["settings.json"] },
    { key: "skills", items: ["skills", "commands", "agents"] },
    { key: "plugins", items: ["plugins"] },
    { key: "projects", items: ["projects"] },
  ] as const;
  async function updateAccount(params: Record<string, unknown>) {
    const r = await call("account.update", params).catch((e) => ({ error: String(e) }));
    accErr = r?.error ? errText(r.error, r.args) : "";
    loadAccounts();
  }
  async function setFollow(a: Account, items: string[], follow: boolean) {
    const key = `${a.id}:${items[0]}`;
    // settings.json/plugins become Own: hooks, permissions, plugins, shared MCP stop following Utama, so ask first
    if (!follow && (items.includes("settings.json") || items.includes("plugins")) && ownAsk !== key) return void (ownAsk = key);
    ownAsk = "";
    for (const item of items) await updateAccount({ id: a.id, item, follow });
  }
  $effect(() => {
    void cfg.values.accounts; // reload when config changes
    loadAccounts();
  });
  async function createAccount() {
    const r = await call("account.create", { name: accForm.name.trim(), dir: accForm.dir.trim() || undefined, share: accForm.share }).catch((e) => ({ error: String(e) }));
    if (r.error && !r.id) return void (accForm.error = errText(r.error, r.args));
    accForm = { name: "", dir: "", share: [...SHARE_DEFAULT], error: r.error ? errText(r.error, r.args) : "", info: r.skipped?.length ? t("set.acc.skipped", { items: r.skipped.join(", ") }) : "" };
    accOpen = !!(accForm.error || accForm.info);
    loadAccounts();
  }
  async function removeAccount(id: string) {
    if (removeAsk !== id) return void (removeAsk = id);
    removeAsk = "";
    const r = await call("account.remove", { id }).catch((e) => ({ error: String(e) }));
    accErr = r?.error ? errText(r.error, r.args) : "";
    loadAccounts();
  }
  /// GESEKAN 26: "cek koneksi LAN" in Diagnostik: host:port typed by the user, tried from the daemon
  let lan = $state({ addr: "", busy: false, out: "" });
  async function lanCheck() {
    const m = /^\[?([0-9a-fA-F:.]+)\]?:(\d{1,5})$/.exec(lan.addr.trim());
    if (!m) return void (lan.out = t("set.diag.lanBad"));
    lan.busy = true;
    const r = await call("lan.check", { host: m[1], port: Number(m[2]) }).catch(() => ({ error: "bad" }));
    lan.busy = false;
    lan.out = r.result ? tOr(`set.diag.lan.${r.result}`, t("set.diag.lan.error")) : t("set.diag.lanBad");
  }
  let daemon = $state<{ daemon: string; proto: number; msg?: { rate_per_min: number; hop_max: number }; polkit?: boolean } | null>(null);
  // FR-29: edit a profile from the screen; one line = one argument / one env
  type Form = {
    id: string;
    name: string;
    agent: string;
    command: string;
    args: string;
    cwd: string;
    env: EnvRow[];
    secret: string;
    summarize: boolean;
    notify: boolean;
    checkpoints: boolean;
    saver: "" | "on" | "off"; // FR-27: "" = follow Settings › Harness
    permission: string;
    policy: string; // SEC-5 / msg.rs Policy: auto, confirm, deny
    account: string;
    isNew: boolean;
  };
  let form = $state<Form | null>(null);
  let base = ""; // the form as it was opened or last saved: an untouched form follows config.toml
  const BUILTIN = ["shell", "claude", "codex", "opencode", "omp", "commandcode", "gemini", "agy"];

  function edit(p: Profile, copy = false) {
    let id = p.id;
    if (copy) for (let n = 2; cfg.values.profiles.some((x) => x.id === id); n++) id = `${p.id}-${n}`;
    form = {
      id,
      name: copy ? `${p.name} ${id.split("-").at(-1)}` : p.name,
      agent: p.agent,
      account: p.account ?? "",
      command: p.command,
      args: p.args.join("\n"),
      cwd: p.cwd,
      env: envRows(p.env), // env values aren't sent to the UI; fill them in again to change them
      secret: p.secret_env.map((x) => `${x.name}=${x.ref}`).join("\n"),
      summarize: p.summarize,
      notify: p.notify,
      checkpoints: p.checkpoints !== false,
      saver: p.token_saver === true ? "on" : p.token_saver === false ? "off" : "",
      permission: p.permission ?? "default",
      policy: p.policy ?? "auto",
      isNew: copy,
    };
    base = JSON.stringify(form);
  }

  /// Gembala.pen 30: "+ Profile" adds an empty profile; its id is made unique since ids are used in config.toml.
  /// The daemon tells the agent from the command, so the page's own agent is filled in there.
  function blank() {
    const like = profs[0];
    let id = "profile";
    for (let n = 2; cfg.values.profiles.some((x) => x.id === id); n++) id = `profile-${n}`;
    form = {
      id,
      name: t("set.prof.newName"),
      agent: like?.agent ?? "shell",
      account: "",
      command: like?.command ?? "",
      args: "",
      cwd: "",
      env: [],
      secret: "",
      summarize: true,
      notify: true,
      checkpoints: true,
      saver: "",
      permission: "default",
      policy: "auto",
      isNew: true,
    };
  }

  const pairs = (text: string) =>
    Object.fromEntries(text.split("\n").map((l) => l.trim()).filter((l) => l.includes("=")).map((l) => [l.slice(0, l.indexOf("=")).trim(), l.slice(l.indexOf("=") + 1).trim()]));

  async function saveForm() {
    if (!form) return;
    failed = "";
    // only the env that's filled in; what's left empty keeps the old value in the file
    const profile = {
      id: form.id.trim(),
      name: form.name.trim(),
      command: form.command.trim(),
      args: form.args.split("\n").map((a) => a.trim()).filter(Boolean),
      cwd: form.cwd.trim(),
      env: envPatch(form.env),
      secret_env: pairs(form.secret),
      summarize: form.summarize,
      notify: form.notify,
      checkpoints: form.checkpoints,
      token_saver: form.saver === "" ? null : form.saver === "on",
      permission: form.permission,
      policy: form.policy,
      account: form.account,
    };
    const r = await call("profile.save", { profile }).catch((e) => ({ error: String(e) }));
    if (r.error) return void (failed = errText(r.error, r.args));
    if (form) form = { ...form, isNew: false };
    base = JSON.stringify(form);
    follow();
  }

  async function resetProfile(id: string) {
    failed = "";
    const r = await call("profile.reset", { id }).catch((e) => ({ error: String(e) }));
    if (r.error) return void (failed = errText(r.error, r.args));
    base = JSON.stringify(form);
    follow();
  }
  /// show the profile as config.toml has it now; one that is gone gives way to the first of the page
  function follow() {
    if (form?.isNew || (form && JSON.stringify(form) !== base)) return;
    const p = profs.find((x) => x.id === form?.id) ?? profs[0];
    if (p) edit(p);
    else form = null;
  }
  let resetAsk = $state(false);

  /// FR-48: delete Gembala's config, layout, hooks, and Keychain secret, then quit
  async function reset() {
    await call("daemon.reset").catch(() => {});
    await invoke("forget_secret").catch(() => {});
    await invoke("quit");
  }

  // FR-114: paired devices and remote daemon version per connected SSH host
  let hostPairs = $state<Record<string, PairList>>({});
  let hostVer = $state<Record<string, string>>({});
  let hostStats = $state<Record<string, HostStats>>({});
  let hostAuto = $state<Record<string, { systemd: boolean; unit: boolean }>>({});
  let hostErr = $state("");
  let hostDelAsk = $state("");
  let hostName = $state<{ host: string; to: string } | null>(null); // FR-114 (9): the shown name being typed
  function saveHostName() {
    if (hostName) onHostRename(hostName.host, hostName.to);
    hostName = null;
  }
  let devDelAsk = $state("");
  const hostStateCls = (s: HostItem["state"]) => (s === "ok" ? "approved" : s === "outdated" ? "broken" : s === "off" ? "" : "changed");
  const pairDate = (since: number) => (since ? new Date(since * 1000).toLocaleDateString(loc(), { day: "numeric", month: "short", year: "numeric" }) : "");
  async function loadHostPairs(name: string) {
    const [pl, info] = await Promise.all([
      call("pair.list", {}, name).catch(() => null),
      call("daemon.info", {}, name).catch(() => null),
    ]);
    if (pl && Array.isArray(pl.active)) hostPairs = { ...hostPairs, [name]: pl };
    if (info?.daemon) hostVer = { ...hostVer, [name]: String(info.daemon) };
    // FR-125: a host older than these methods just shows no machine rows
    const [stats, auto] = await Promise.all([call("host.stats", {}, name).catch(() => null), call("host.autostart", {}, name).catch(() => null)]);
    if (stats?.ram && stats?.agents) hostStats = { ...hostStats, [name]: stats };
    if (auto) hostAuto = { ...hostAuto, [name]: auto };
    if (stats) void loadHostAgents(name);
  }
  type HostAgent = { agent: string; name: string; installed: boolean; version?: string | null; install: string };
  let hostAgents = $state<Record<string, HostAgent[]>>({});
  let agentsBusy = $state("");
  async function loadHostAgents(name: string, refresh = false) {
    agentsBusy = name;
    const l = await call("agents.detect", { refresh }, name).catch(() => null);
    if (Array.isArray(l)) hostAgents = { ...hostAgents, [name]: l };
    agentsBusy = "";
  }
  /// FR-125: write (or remove) the host's systemd user unit, so its daemon comes back after a restart
  async function setAutostart(host: string, on: boolean) {
    hostErr = "";
    const r = await call("host.autostart", { on }, host).catch((e) => ({ error: String(e) }));
    if (r?.error) hostErr = String(r.error).includes("no_systemd") ? t("set.host.noSystemd", { host }) : errText(r.error, r.args);
    else hostAuto = { ...hostAuto, [host]: r };
  }
  // FR-127 / SEC-46: the code is shown once, here only; the fingerprint kept on this Mac tells when somebody else changed it
  let sshCode = $state<{ host: string; code: string } | null>(null);
  let sshCopied = $state(false);
  const FP = "gembala.console.";
  let sshFp = $state<Record<string, string>>({});
  $effect(() => {
    for (const [h, c] of Object.entries(consoles)) {
      if (sshFp[h] !== undefined) continue;
      const kept = localStorage.getItem(FP + h) ?? "";
      if (!kept && c.on) localStorage.setItem(FP + h, c.fp);
      sshFp[h] = kept || (c.on ? c.fp : "");
    }
  });
  async function sshAct(host: string, method: "console.enable" | "console.disable" | "console.kick", params: Record<string, unknown> = {}) {
    hostErr = "";
    if (method !== "console.kick") sshCode = null;
    const r = await call(method, params, host).catch((e) => ({ error: String(e) }));
    if (r?.error) return void (hostErr = errText(r.error, r.args));
    if (method === "console.kick") return;
    const fp = String(r?.status?.fp ?? "");
    sshFp[host] = fp;
    fp ? localStorage.setItem(FP + host, fp) : localStorage.removeItem(FP + host);
    sshCopied = false;
    if (r?.code) sshCode = { host, code: String(r.code) };
  }
  const newCode = (host: string) => sshAct(host, "console.enable", { lang: loc().startsWith("id") ? "id" : "en", name: host });
  async function setIdle(host: string, mins: number) {
    hostErr = "";
    const r = await call("host.idle", { mins }, host).catch((e) => ({ error: String(e) }));
    if (r?.error) hostErr = errText(r.error, r.args);
    else hostStats[host].idle_sleep = r.idle_sleep;
  }
  async function pairAct(host: string, method: "pair.approve" | "pair.reject" | "pair.remove", id: string) {
    hostErr = "";
    devDelAsk = "";
    const r = await call(method, { id }, host).catch((e) => ({ error: String(e) }));
    if (r?.error) return void (hostErr = errText(r.error, r.args));
    if (r && Array.isArray(r.active)) hostPairs = { ...hostPairs, [host]: r };
    else loadHostPairs(host);
  }
  $effect(() => {
    if (sec !== "host") return;
    for (const h of hosts) if (h.state === "ok") loadHostPairs(h.name);
  });
  // FR-60: Gembala-owned processes, refreshed every 2 seconds while this section is open
  type Proc = { pid: number; ppid: number; rss_kb: number; cpu: number; role: string; name: string };
  // label: set.proc.role.<role>, keterangan: set.proc.role.<role>Sub
  let procs = $state<Proc[]>([]);
  let panePid = $state<Record<number, string>>({});
  let paneTitle = $state<Record<string, string>>({});
  let macUsed = $state(0); // bytes
  let stopAsk = $state(false);
  async function loadProcs() {
    procs = (await invoke<Proc[] | null>("proc_list").catch(() => null)) ?? [];
    const ids: number[] = await call("pane.list").catch(() => []);
    const infos = await Promise.all(ids.map((pane) => call("pane.info", { pane }).catch(() => null)));
    panePid = Object.fromEntries(infos.filter((i) => i?.pid).map((i) => [i.pid, i.pane_name]));
    // pen 237: a pane is called by its tab title where it has one; what this Mac has in use, for the line beside the total
    paneTitle = Object.fromEntries(infos.filter((i) => i?.pane_name && i.title).map((i) => [i.pane_name, i.title]));
    macUsed = await call("host.stats").then((s) => (s?.ram?.total ? s.ram.total - s.ram.available : 0), () => 0);
  }
  // FR-46 (pen 302): what the daemon holds right now; asked only while the page shows it
  let awake = $state<{ held: boolean; agents: number; ac: boolean } | null>(null);
  $effect(() => {
    if (sec !== "umum" || !cfg.values.awake?.on) return void (awake = null);
    const read = () => call("awake.status").then((r) => (awake = r), () => {});
    read();
    const t = setInterval(read, 2000);
    return () => clearInterval(t);
  });
  $effect(() => {
    if (sec !== "proses") return;
    loadProcs();
    const t = setInterval(loadProcs, 2000);
    return () => clearInterval(t);
  });
  /// pane name from the nearest parent shell
  function paneOf(p: Proc): string {
    const by = new Map(procs.map((x) => [x.pid, x]));
    for (let q: Proc | undefined = p; q; q = by.get(q.ppid)) if (panePid[q.pid]) return panePid[q.pid];
    return "";
  }
  const mb = (kb: number) => `${Math.round(kb / 1024)} MB`;
  // one row per pane (total RAM/CPU of all its processes), details open per pane; panes with only a shell at the bottom
  const SHELLS = ["zsh", "bash", "fish", "sh", "login"];
  const AGENT_BIN = ["claude", "codex", "opencode", "omp", "commandcode", "gemini", "agy", "antigravity"];
  const paneGroups = $derived.by(() => {
    const g = new Map<string, Proc[]>();
    for (const p of procs.filter((p) => p.role === "pane")) {
      const k = paneOf(p) || "";
      g.set(k, [...(g.get(k) ?? []), p]);
    }
    return [...g].map(([name, ps]) => {
      const run = ps.find((p) => AGENT_BIN.includes(p.name))?.name ?? ps.find((p) => !SHELLS.includes(p.name))?.name;
      return { name, ps, run: run ?? "", idle: !run, rss: ps.reduce((s, p) => s + p.rss_kb, 0), cpu: ps.reduce((s, p) => s + p.cpu, 0) };
    }).sort((a, b) => +a.idle - +b.idle || b.rss - a.rss);
  });
  let openGroups = $state<string[]>([]);
  // TECH 76.13: the stretch under the cursor or focus, the colour slot each pane holds while the page is open
  let hot = $state<number | null>(null);
  // the balloon hangs under the stretch it is about, kept inside the card
  let segs = $state<HTMLElement[]>([]);
  let hotX = $state(0);
  function heat(i: number | null) {
    hot = i;
    const el = i === null ? null : segs[i];
    if (el?.parentElement) hotX = Math.max(0, Math.min(el.offsetLeft, el.parentElement.clientWidth - 236));
  }
  /// "612 MB" below a gigabyte, "1,5 GB" from there on
  const gbs = (bytes: number) => `${(bytes / 1024 ** 3).toLocaleString(loc(), { maximumFractionDigits: 1 })} GB`;
  const size = (kb: number) => (kb >= 1024 * 1024 ? gbs(kb * 1024) : mb(kb));
  const titleOf = (name: string) => paneTitle[name] || name || t("set.proc.otherPane");
  const pct = (p: RamPart) => String(total.rss ? Math.round((p.rss / total.rss) * 100) : 0);
  const heldHue = new Map<string, number>();
  const partName = (p: RamPart) => (p.kind === "self" ? t("set.proc.total") : p.kind === "rest" ? tn("set.proc.rest", p.names.length) : titleOf(p.name));
  const partTip = (p: RamPart) => t("set.proc.part", { name: partName(p), ram: mb(p.rss), pct: pct(p), cpu: p.cpu.toFixed(1) });
  /// a click on a stretch opens its pane rows (the small ones for "rest") and brings the first into view
  async function showPart(p: RamPart) {
    if (p.kind !== "self") openGroups = [...new Set([...openGroups, ...p.names])];
    await tick();
    const row = body?.querySelector<HTMLElement>(p.kind === "self" ? "[data-own]" : `[data-g="${CSS.escape(p.names[0] ?? "")}"]`);
    row?.scrollIntoView({ block: "center" });
    if (p.kind !== "self") row?.focus({ preventScroll: true });
  }
  const total = $derived({ rss: procs.reduce((s, p) => s + p.rss_kb, 0), cpu: procs.reduce((s, p) => s + p.cpu, 0) });
  // svelte-ignore state_referenced_locally
  let sec = $state<Section>(SECTIONS.find((s) => s === start) ?? "umum");
  /// page inside a section: "more" = Lanjutan; agent also has "akun", "addon" and "prof:<agent>"
  let sub = $state("");
  /// pen 178: an existing profile's Advanced page (same form, same Save)
  let profMore = $state(false);
  let q = $state("");
  let body = $state<HTMLElement>();
  function go(s: Section, page = "") {
    [sec, sub, form, mcpEdit, ai, review] = [s, page, null, null, null, null];
    profMore = false;
    if (page.startsWith("prof:")) follow();
    if (body) body.scrollTop = 0;
  }
  const hits = $derived(find(q, tOr, cfg.values.ui.mode === "simple"));
  /// a search result opens its page with the setting in view and focused
  async function jump(h: (typeof hits)[number]) {
    go(h.sec, h.sub);
    await tick();
    const el = [...(body?.querySelectorAll<HTMLElement>("[aria-label]") ?? [])].find((x) => x.getAttribute("aria-label") === h.label);
    el?.scrollIntoView({ block: "center" });
    el?.focus();
  }
  const profAgent = $derived(sub.startsWith("prof:") ? sub.slice(5) : "");
  const profs = $derived(cfg.values.profiles.filter((p) => p.agent === profAgent));
  const nameOf = (agent: string) => agents.find((a) => a.agent === agent)?.name ?? cfg.values.profiles.find((p) => p.agent === agent)?.name ?? agent;
  $effect(() => {
    void profs;
    untrack(() => profAgent && follow());
  });
  const subTitle = $derived(sub === "more" ? t(sec === "keamanan" ? "set.sec.inOut" : sec === "umum" ? "set.nav.kabar" : "set.more") : sub ? (profAgent ? (profMore && form && form.name !== nameOf(profAgent) ? `${nameOf(profAgent)}, ${form.name}` : nameOf(profAgent)) : t(`set.nav.${sub}` as "set.nav.akun")) : "");
  const subDesc = $derived(profAgent ? t(profMore ? "set.desc.profMore" : "set.desc.prof") : tOr(`set.desc.${sec}.${sub}`, t("set.desc.more")));
  let failed = $state("");
  let keys = $state<[string, string, string][]>([]);
  let keyErrors = $state<string[]>([]);
  let keyEdit = $state<{ id: string; combo: string } | null>(null);
  // FR-55: Warp-style agent toolbar editor (drag between sides, × removes, available list); written to [toolbar]
  const CHIPS = ["attach", "diff", "rich_input", "cwd", "branch", "settings"]; // label: toolbar.chip.<id>
  const TB_DEFAULT = { left: ["attach", "diff", "rich_input"], right: ["cwd", "branch", "settings"] };
  type Zone = "left" | "right";
  const tb = $derived({ left: [...(cfg.values.toolbar?.left ?? TB_DEFAULT.left)], right: [...(cfg.values.toolbar?.right ?? TB_DEFAULT.right)] });
  const spare = $derived(CHIPS.filter((c) => !tb.left.includes(c) && !tb.right.includes(c)));
  async function saveTb(next: Record<Zone, string[]>) {
    failed = "";
    for (const z of ["left", "right"] as Zone[]) {
      const r = await call("config.set", { section: "toolbar", key: z, value: next[z] }).catch((e) => ({ error: String(e) }));
      if (r.error) failed = errText(r.error, r.args);
    }
  }
  let tbDrag = $state<{ z: Zone; i: number } | null>(null);
  /// chip drag: pointer (HTML drag clashes with Tauri file drop), target = chip or zone under the cursor
  function tbStart(e: PointerEvent, z: Zone, i: number) {
    if (e.button !== 0 || (e.target as HTMLElement).closest(".tbx")) return;
    tbDrag = { z, i };
    const up = (u: PointerEvent) => {
      window.removeEventListener("pointerup", up);
      const from = tbDrag;
      tbDrag = null;
      const hit = document.elementFromPoint(u.clientX, u.clientY)?.closest<HTMLElement>("[data-tbz]");
      if (!from || !hit) return;
      const to = hit.dataset.tbz as Zone;
      const at = hit.dataset.tbi ? +hit.dataset.tbi : tb[to].length;
      const next = { left: [...tb.left], right: [...tb.right] };
      const [chip] = next[from.z].splice(from.i, 1);
      next[to].splice(from.z === to && at > from.i ? at - 1 : at, 0, chip);
      saveTb(next);
    };
    window.addEventListener("pointerup", up);
  }

  // order and names same as the app menu (lib.rs)
  const GROUPS = [["tab.", "menu.tab"], ["pane.", "menu.pane"], ["term.", "menu.view"], ["msg.", "menu.msg"]] as const;

  /// FR-39: combos written as text (WKWebView doesn't pass every ⌘ combo to the page)
  async function saveKey(id: string, combo: string) {
    failed = "";
    keyEdit = null;
    const r = await call("keys.set", { action: id, combo: combo.trim() }).catch((e) => ({ error: String(e) }));
    if (r.error) failed = errText(r.error, r.args);
  }
  let version = $state("");
  let agents = $state<Agent[]>([]);
  let detecting = $state(false);
  // FR-78 (Gembala.pen 32): add-ons per launch; the daemon writes config.toml and the MCP file, the page follows cfg
  const addons = $derived(cfg.values.addons ?? { plugins: [], mcp: [] });
  /// the workspaces whose default Claude account this is (the main account also covers the ones that never picked)
  const usedIn = (a: { id: string; main?: boolean }) =>
    workspaces.filter((w) => (w.accounts?.claude ? w.accounts.claude === a.id : !!a.main)).map((w) => w.name).join(", ");
  const wsName = (id: string) => workspaces.find((w) => w.id === id)?.name ?? id;
  const MCP_TEMPLATE = '{\n  "mcpServers": {\n    "name": { "command": "npx", "args": ["-y", "mcp-package"] }\n  }\n}';
  let addonErr = $state("");
  let mcpEdit = $state<{ ws: string; text: string; strict: boolean; had: boolean; error: string } | null>(null);
  let rtk = $state<string | null | undefined>(undefined);
  $effect(() => {
    if (sub === "addon" && rtk === undefined) call("addon.status", {}).then((r) => (rtk = r?.rtk ?? null), () => (rtk = null));
  });
  async function plugin(params: Record<string, unknown>) {
    const r = await call("addon.plugin", params).catch((e) => ({ error: String(e) }));
    addonErr = r?.error ? errText(r.error, r.args) : "";
  }
  async function addPlugin() {
    const path = await invoke<string | null>("pick_folder");
    if (path) plugin({ path });
  }
  async function openMcp(ws: string) {
    const r = await call("addon.mcp.get", { workspace: ws }).catch(() => null);
    const pretty = (t: string) => {
      try {
        return JSON.stringify(JSON.parse(t), null, 2);
      } catch {
        return t;
      }
    };
    mcpEdit = { ws, text: r?.text?.trim() ? pretty(r.text) : MCP_TEMPLATE, strict: r?.strict ?? false, had: !!r?.text, error: "" };
  }
  async function saveMcp(off = false) {
    if (!mcpEdit) return;
    const r = await call("addon.mcp.set", { workspace: mcpEdit.ws, text: off ? "" : mcpEdit.text, strict: mcpEdit.strict }).catch((e) => ({ error: String(e) }));
    if (r?.error) mcpEdit.error = errText(r.error, r.args);
    else mcpEdit = null;
  }
  /// Kind of hook the daemon installs (core/src/profile.rs `hook_files`); source of each agent's pane status.
  const HOOK: Record<string, string> = {
    claude: "set.agent.hook.claude",
    codex: "hook notify",
    omp: "hook omp-gembala.ts",
    opencode: "plugin opencode-gembala.js",
    commandcode: "mod commandcode-gembala.mjs",
    agy: "status line per session",
  }; // claude's label is translated (tOr), the rest are file names
  /// The Account row shows for profiles that run Claude: agent claude, or its command is claude.
  const runsClaude = (f: Form) => f.agent === "claude" || /^claude(\s|-|$)/.test(f.command.trim());
  /// env: one line = one NAME and value; lines without a value are dropped on save (old value stays)
  function envAdd() {
    if (form) form.env = [...form.env, { name: "", value: "" }];
  }
  function envDel(i: number) {
    if (form) form.env = form.env.filter((_, j) => j !== i);
  }

  /// FR-28: detection through the login shell; "Check again" forces a new detection
  async function detect(refresh: boolean) {
    detecting = true;
    agents = await call("agents.detect", { refresh }).catch(() => []);
    detecting = false;
  }
  const ui = $derived(cfg.values.ui);
  /// Gembala.pen 36: brake numbers come from the daemon (core/src/msg.rs through daemon.info), not retyped in the markup
  const rate = $derived(daemon?.msg?.rate_per_min);
  const hops = $derived(daemon?.msg?.hop_max);
  /// The audit log folder is next to config.toml (core/src/daemon.rs Audit::open); the daemon decides its path.
  const auditDir = $derived(cfg.path.replace(/\/[^/]+$/, "") + "/audit");
  /// The emergency button shortcut follows [keys]; its fallback matches MSG_KEYS in ui/src-tauri/src/lib.rs.
  const stopKey = $derived(pretty(keys.find(([id]) => id === "msg.stop")?.[2] || "Cmd+Shift+."));
  /// Folders next to config.toml opened in Finder; the allowed list is in REVEAL (ui/src-tauri/src/lib.rs).
  async function reveal(sub: string) {
    failed = "";
    const r = await invoke("reveal_dir", { config: cfg.path, sub }).catch((e) => String(e));
    if (typeof r === "string" && r) failed = errText(r);
  }

  onMount(async () => {
    detect(false);
    daemon = await call("daemon.info").catch(() => null);
    version = await getVersion();
  });

  // [keys] changed = the menu is rebuilt on the Rust side; fetch the list in effect again
  $effect(() => {
    void cfg.values.keys;
    invoke<[[string, string, string][], string[]]>("shortcuts").then(([k, e]) => {
      keys = k;
      keyErrors = e;
    });
  });

  async function set<K extends keyof Ui>(key: K, value: Ui[K], section = "ui") {
    failed = "";
    const r = await call("config.set", { section, key, value }).catch((e) => ({ error: String(e) }));
    if (r.error) failed = errText(r.error, r.args);
  }
  const setNotify = (key: string, value: boolean | number) => set(key as keyof Ui, value as never, "notify");

  // FR-74 / FR-77 (H5, pen 35/20/21): recipes, Atur pakai AI, review of a draft or of a file changed outside the app
  type Rec = { id: string; status: string; hash?: string; last_used?: number | null; recipe?: { name: string; steps: { id: string; name: string }[] } };
  const hn = $derived(cfg.values.harness ?? { max_rounds: 2, total_mins: 120, fallback_on: ["exit", "timeout", "unknown"], plan_gate: false, token_saver: false, notify_gate: true, notify_blocked: true, notify_done: true });
  const setHn = (key: string, value: unknown) => set(key as keyof Ui, value as never, "harness");
  const usedAt = (s: number) => new Date(s * 1000).toLocaleString(loc(), { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
  let recipes = $state<Rec[]>([]);
  let delAsk = $state("");
  let tpls = $state<{ id: string; recipe: { name: string; steps: { id: string; name: string }[] } }[] | null>(null);
  async function openTemplates() {
    if (tpls) return void (tpls = null);
    const lib = await call("recipe.library").catch(() => null);
    tpls = lib?.templates ?? [];
  }
  let ai = $state<{ target: AiAsk["target"]; id: string; fresh: string; ask: string; profile: string; model: string; section: string; file: string } | null>(null);
  const agentProfiles = $derived(cfg.values.profiles.filter((p) => p.agent !== "shell"));
  /// pen 180 "Dirumusin pakai": the models the picked agent offers (models.list); empty = its own default only
  const aiAgent = $derived(agentProfiles.find((p) => p.id === ai?.profile)?.agent ?? "");
  let aiModels = $state<{ id: string; label: string }[]>([]);
  $effect(() => {
    const a = aiAgent;
    aiModels = [];
    if (a) call("models.list", { agent: a }).then((r) => a === aiAgent && (aiModels = Array.isArray(r?.models) ? r.models : []), () => {});
  });
  let reviewToml = $state(false); // FR-119 pen 79: summary or the TOML diff, one at a time
  let review = $state<{ id: string; who?: string; ask?: string; draft?: AiDraft; text: string; current: string; hash: string; errors: any[]; warnings: any[]; full?: any } | null>(null);
  const chain = (r: Rec) => (r.recipe?.steps ?? []).map((s) => s.name || s.id).join(" → ");
  async function loadRecipes() {
    recipes = (await call("recipe.list").catch(() => [])) as Rec[];
  }
  $effect(() => {
    if (sec === "harness") loadRecipes();
  });
  async function recipeAct(method: string, params: Record<string, unknown>) {
    failed = "";
    const r = await call(method, params).catch((e) => ({ error: String(e) }));
    if (r?.error) failed = errText(r.error, r.args);
    await loadRecipes();
    return !r?.error;
  }
  async function duplicate(id: string) {
    const taken = new Set(recipes.map((r) => r.id));
    const to = [`${id}-salinan`, ...[2, 3, 4, 5].map((n) => `${id}-salinan-${n}`)].find((x) => !taken.has(x));
    if (to) await recipeAct("recipe.duplicate", { id, to });
  }
  function openAi(id = "", target: AiAsk["target"] = "recipe", section = "") {
    go("harness");
    ai = { target, id, fresh: "", ask: "", profile: agentProfiles.find((p) => p.agent === "claude")?.id ?? agentProfiles[0]?.id ?? "", model: "", section, file: "AGENTS.md" };
  }
  const aiReady = $derived(!!ai && !!ai.ask.trim() && !!ai.profile && (ai.target !== "recipe" || !!(ai.id || slug(ai.fresh))));
  function startAi() {
    if (!ai || !aiReady) return;
    const id = ai.target === "recipe" ? ai.id || slug(ai.fresh) : ai.target === "config" ? "config.toml" : ai.file;
    onai({ target: ai.target, id, ask: ai.ask.trim(), profile: ai.profile, model: ai.model, section: ai.section, file: ai.file });
    ai = null;
  }
  // FR-77: opened from the palette or a section header
  onMount(() => {
    if (aiOpen !== null) openAi("", aiOpen ? "config" : "recipe", aiOpen);
  });
  /// a recipe edited outside the app: its text, approved as is (no diff to show)
  async function reviewFile(id: string) {
    const r = await call("recipe.get", { id }).catch(() => null);
    if (r) review = { id, text: r.text, current: r.text, hash: r.hash, errors: r.errors ?? [], warnings: r.warnings ?? [], full: r.full };
  }
  async function reviewDraft(d: AiDraft) {
    const r = await call(d.kind === "config" ? "config.draft_get" : "recipe.draft_get", { draft: d.draft, id: d.id }).catch(() => null);
    if (r?.exists) review = { id: d.id, who: d.who, ask: d.ask, draft: d, text: r.text, current: r.current, hash: r.hash, errors: r.errors ?? [], warnings: r.warnings ?? [], full: r.full };
  }
  async function approveReview() {
    if (!review) return;
    const ok = review.draft
      ? await recipeAct(review.draft.kind === "config" ? "config.draft_apply" : "recipe.draft_apply", { draft: review.draft.draft, id: review.id, hash: review.hash })
      : await recipeAct("recipe.approve", { id: review.id, hash: review.hash });
    if (!ok) return;
    if (review.draft) ondraft(review.draft.draft);
    review = null;
  }
  // FR-82: "0.1.1 udah keluar · dicek 10 Nov 09.12" / "Udah versi terbaru · …" / never checked
  const updLine = $derived.by(() => {
    const at = upd?.at ?? upd?.failed_at;
    const when = at ? ` · ${t("set.upd.checked", { at: new Date(at * 1000).toLocaleString(loc(), { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }) })}` : "";
    if (!upd?.latest) return (upd?.failed_at ? t("set.upd.failed") : t("set.upd.never")) + when;
    return (newer(upd.latest, version) ? t("set.upd.new", { v: upd.latest }) : t("set.upd.latest")) + when;
  });

  // FR-80 (Gembala.pen 39/40): the user's own bot. Pairing answers at once; the result arrives as `telegram.changed` (tg)
  let tgToken = $state("");
  let tgBusy = $state(false);
  let tgErr = $state("");
  let tgDrop = $state(false); // "Lepas" clicked once, the next click unpairs
  const tgLinked = $derived(!!tg?.name && tg.state !== "off");
  $effect(() => {
    void tg;
    tgBusy = false;
  });
  async function tgPair() {
    [tgErr, tgBusy] = ["", true];
    const r = await call("telegram.pair", { token: tgToken }).catch((e) => ({ error: String(e) }));
    if (r?.error) [tgErr, tgBusy] = [errText(r.error), false];
    else tgToken = "";
  }
  async function tgUnpair() {
    if (!tgDrop) return (tgDrop = true);
    tgDrop = false;
    await call("telegram.unpair", {}).catch(() => {});
  }
  const setTg = (key: string, value: unknown) => set(key as keyof Ui, value as never, "telegram");
  const tgSkipped = (w: string) => (cfg.values.telegram?.snippet_off ?? []).includes(w);
  const tgSkip = (w: string) => {
    const cur = cfg.values.telegram?.snippet_off ?? [];
    setTg("snippet_off", tgSkipped(w) ? cur.filter((x) => x !== w) : [...cur, w]);
  };
  const TG_CMDS = ["plain", "reply", "photo", "to", "open", "status", "look"] as const;

</script>

{#snippet editor()}
  {#if form}
    {@const claude = runsClaude(form)}
    <!-- a new profile shows every field on one page; an existing one keeps the rare ones on its Advanced page (pen 115, 178) -->
    {@const all = form.isNew}
    {#if all || !profMore}
      <!-- FR-29 + SEC-5: open profile card -->
      <h4>{t("set.prof.how")}</h4>
      <section>
        {#if all}
      <div class="row">
        <span class="grow">{t("set.prof.name")}</span>
        <input class="tin" bind:value={form.name} aria-label={t("set.prof.nameAria")} />
      </div>
      {#if form.isNew}
        <div class="row">
          <span class="grow">Id<small>{t("set.prof.idSub")}</small></span>
          <input class="tin mono" bind:value={form.id} spellcheck="false" aria-label={t("set.prof.idAria")} />
        </div>
      {/if}
      <div class="row col">
        <span>{t("set.prof.args")}<small>{t("set.prof.argsSub")}</small></span>
        <textarea class="tin mono" bind:value={form.args} rows="2" spellcheck="false" aria-label={t("set.prof.args")}></textarea>
      </div>
        {/if}
      <div class="row">
        <span class="grow">{t("set.prof.command")}</span>
        <input class="tin mono" bind:value={form.command} placeholder={t("set.prof.commandPh")} spellcheck="false" aria-label={t("set.prof.command")} />
      </div>
      {#if claude && cfg.values.accounts?.length}
        <div class="row">
          <span class="grow">{t("set.prof.account")}<small>{t("set.prof.accountSub")}</small></span>
          <select aria-label={t("set.prof.accountAria")} bind:value={form.account}
            ><option value="">{t("acc.main")}</option>{#each cfg.values.accounts.filter((a) => a.agent === "claude") as a (a.id)}<option value={a.id}>{a.name}</option>{/each}</select
          >
        </div>
      {/if}
      <div class="row">
        <span class="grow">{t("set.prof.folder")}<small>{t("set.prof.folderSub")}</small></span>
        <input class="tin mono" bind:value={form.cwd} placeholder={t("set.prof.folderSub")} spellcheck="false" aria-label={t("set.prof.folder")} />
      </div>
      <div class="row col">
        <span>Env<small>{t("set.prof.envSub")}</small></span>
        {#each form.env as e, i (i)}
          <div class="envrow">
            <input class="tin mono" bind:value={e.name} placeholder={t("set.prof.envNamePh")} spellcheck="false" aria-label={t("set.prof.envName", { n: i + 1 })} />
            <input class="tin mono" bind:value={e.value} placeholder={t("set.prof.envValuePh")} spellcheck="false" aria-label={t("set.prof.envValue", { n: i + 1 })} />
            <button class="mini" aria-label={t("set.prof.envDel", { name: e.name || i + 1 })} onclick={() => envDel(i)}>×</button>
          </div>
        {/each}
        <button class="mini addrow" onclick={envAdd}>+ Env</button>
      </div>
      <div class="row col">
        <span>{t("set.prof.secret")}<small><code>{t("set.prof.envNamePh")}=op://vault/item/field</code> {t("common.or")} <code>{t("set.prof.envNamePh")}=keychain:service/{t("set.prof.secretAcct")}</code></small></span>
        <textarea class="tin mono" bind:value={form.secret} rows="2" spellcheck="false" aria-label={t("set.prof.secret")}></textarea>
      </div>
      </section>
      <h4>{t("set.prof.running")}{#if !all}<button class="lnk" onclick={() => (profMore = true)}>{t("set.more")}<Icon name="right" size={12} /></button>{/if}</h4>
      <section>
      <div class="row">
        <span class="grow">{t("set.prof.perm")}<small>{t("set.prof.permSub")}</small></span>
        <span class="seg" role="group" aria-label={t("set.prof.permAria")}>
          {#each ["default", "auto"] as const as v}
            <button class:on={form.permission === v} onclick={() => form && (form.permission = v)}>{t(`set.prof.perm.${v}`)}</button>
          {/each}
        </span>
      </div>
      <div class="row">
        <span class="grow">{t("set.prof.policy")}<small>{t("set.prof.policySub")}</small></span>
        <span class="seg" role="group" aria-label={t("set.prof.policy")}>
          {#each ["auto", "confirm", "deny"] as const as v}
            <button class:on={form.policy === v} onclick={() => form && (form.policy = v)}>{t(`policy.${v}`)}</button>
          {/each}
        </span>
      </div>
      {#if form.agent !== "shell"}
        <div class="row">
          <span class="grow">{t("set.prof.saver")}<small>{t("set.prof.saverSub")}</small></span>
          <span class="seg" role="group" aria-label={t("set.prof.saver")}>
            {#each ["", "on", "off"] as const as v}
              <button class:on={form.saver === v} onclick={() => form && (form.saver = v)}>{t(`set.prof.saver.${v || "follow"}`)}</button>
            {/each}
          </span>
        </div>
      {/if}
      <div class="row">
        <span class="grow">{t("set.prof.checkpoints")}<small>{t("set.prof.checkpointsSub")}</small></span>
        <input type="checkbox" role="switch" bind:checked={form.checkpoints} aria-label={t("set.prof.checkpoints")} />
      </div>
        {#if all}
      <div class="row">
        <span class="grow">{t("set.prof.summarize")}</span>
        <input type="checkbox" role="switch" bind:checked={form.summarize} aria-label={t("set.prof.summarize")} />
      </div>
      <div class="row">
        <span class="grow">{t("set.prof.notify")}</span>
        <input type="checkbox" role="switch" bind:checked={form.notify} aria-label={t("set.prof.notify")} />
      </div>
        {/if}
      </section>
    {:else}
      <h4>{t("set.prof.profileH")}</h4>
      <section>
      <div class="row">
        <span class="grow">{t("set.prof.name")}</span>
        <input class="tin" bind:value={form.name} aria-label={t("set.prof.nameAria")} />
      </div>
        <div class="row"><span class="grow">Id<small>{t("set.prof.idSub")}</small></span><span class="m mono">{form.id}</span></div>
      <div class="row col">
        <span>{t("set.prof.args")}<small>{t("set.prof.argsSub")}</small></span>
        <textarea class="tin mono" bind:value={form.args} rows="2" spellcheck="false" aria-label={t("set.prof.args")}></textarea>
      </div>
      </section>
      <h4>{t("set.prof.running")}</h4>
      <section>
      <div class="row">
        <span class="grow">{t("set.prof.checkpoints")}<small>{t("set.prof.checkpointsSub")}</small></span>
        <input type="checkbox" role="switch" bind:checked={form.checkpoints} aria-label={t("set.prof.checkpoints")} />
      </div>
      {#if form.agent !== "shell"}
        <div class="row">
          <span class="grow">{t("set.prof.saver")}<small>{t("set.prof.saverSub")}</small></span>
          <span class="seg" role="group" aria-label={t("set.prof.saver")}>
            {#each ["", "on", "off"] as const as v}
              <button class:on={form.saver === v} onclick={() => form && (form.saver = v)}>{t(`set.prof.saver.${v || "follow"}`)}</button>
            {/each}
          </span>
        </div>
      {/if}
      <div class="row">
        <span class="grow">{t("set.prof.summarize")}</span>
        <input type="checkbox" role="switch" bind:checked={form.summarize} aria-label={t("set.prof.summarize")} />
      </div>
      <div class="row">
        <span class="grow">{t("set.prof.notify")}</span>
        <input type="checkbox" role="switch" bind:checked={form.notify} aria-label={t("set.prof.notify")} />
      </div>
      </section>
      <h4>{t("set.prof.dangerH")}</h4>
      <section>
        <div class="row">
          <span class="grow">{BUILTIN.includes(form.id) ? t("set.prof.reset") : t("set.prof.delete")}<small>{BUILTIN.includes(form.id) ? t("set.prof.resetSub") : t("set.prof.deleteSub")}</small></span>
          <button class="mini" class:danger={!BUILTIN.includes(form.id)} onclick={() => form && resetProfile(form.id)}>{BUILTIN.includes(form.id) ? t("set.prof.resetBtn") : t("set.prof.deleteBtn")}</button>
        </div>
      </section>
    {/if}
    <div class="foot">
      <span class="acts">
        <button class="mini" onclick={() => ((form = null), follow())}>{t("common.cancel")}</button>
        <button class="mini pri" onclick={saveForm}>{t("common.save")}</button>
      </span>
    </div>
  {/if}
{/snippet}

{#snippet caps(text: string)}
  {#each text.match(/[⌘⇧⌥⌃]|[^⌘⇧⌥⌃+]+|\+$/g) ?? [] as k}<kbd>{k}</kbd>{/each}
{/snippet}
{#snippet link(name: string, note: string, open: () => void, n = "")}
  <button class="row to" onclick={open}><span class="grow">{name}<small>{note}</small></span>{#if n}<span class="m">{n}</span>{/if}<Icon name="right" size={14} /></button>
{/snippet}
<!-- FR-119 item 5: settings that rarely change move one page down; none are removed -->
{#snippet more(note: "set.moreIs.tampilan" | "set.moreIs.harness" | "set.moreIs.keamanan")}
  <section class="more">{@render link(t(sec === "keamanan" ? "set.sec.inOut" : "set.more"), t(note), () => go(sec, "more"))}</section>
{/snippet}

<!-- Esc with the "add account" form open closes the form, not Settings; the page key handler leaves Settings alone while a field has focus -->
<svelte:window onkeydown={(e) => e.key === "Escape" && (ai ? (e.preventDefault(), e.stopPropagation(), (ai = null)) : accOpen && (e.preventDefault(), (accOpen = false)))} />

<div class="veil" role="presentation" onpointerdown={(e) => e.target === e.currentTarget && onclose()}>
  <div class="modal" role="dialog" aria-label={t("set.title")}>
    <nav aria-label={t("set.title")}>
      <label class="find"><Icon name="search" size={13} /><input bind:value={q} placeholder={t("set.find")} aria-label={t("set.find")} spellcheck="false"
        onkeydown={(e) => (e.key === "Enter" && hits[0] ? jump(hits[0]) : e.key === "Escape" && q && (e.stopPropagation(), (q = "")))} /></label>
      {#if q.trim()}
        {#each hits as h (h.sec + h.sub + h.label)}
          <button class="hit" onclick={() => jump(h)}><span>{h.label}</span><small>{h.page}</small></button>
        {:else}
          <small class="none">{t("set.findNone")}</small>
        {/each}
      {:else}
        <!-- FR-97: Simple mode keeps the machine-room pages out of the menu (still reachable by switching to Full) -->
        {#each NAV as g (g.id)}
          <span class="gname">{t(`set.group.${g.id}` as "set.group.app")}</span>
          {#each g.items.filter(([k]) => ui.mode !== "simple" || !FULL_ONLY.includes(k)) as [k, icon] (k)}
            <button class:on={k === sec} aria-current={k === sec ? "page" : undefined} onclick={() => go(k)}><Icon name={icon} size={15} />{t(`set.nav.${k}`)}</button>
          {/each}
        {/each}
      {/if}
    </nav>
    <div class="body" bind:this={body}>
      <header>
        {#if sub}<button class="sq" aria-label={t("set.back")} onclick={() => (profMore ? (profMore = false) : go(sec))}><Icon name="left" size={14} /></button>{/if}
        <span class="ttl">
          <h3>{#if sub}<button class="crumb" onclick={() => go(sec)}>{t(`set.nav.${sec}`)}</button><Icon name="right" size={15} />{/if}{sub ? subTitle : t(`set.nav.${sec}`)}</h3>
          <p>{sub ? subDesc : t(`set.desc.${sec}`)}</p>
        </span>
        <!-- FR-77: "Atur pakai AI" in the head of each settings part, on its config.toml section -->
        {#if ["umum", "tampilan", "agent", "pintasan", "toolbar", "telegram"].includes(sec)}
          <button class="mini" title={tOr(`set.aiEx.${sec}`, t("set.aiEx.default"))} onclick={() => openAi("", "config", sec)}>{t("hn.set.aiTitle")}</button>
        {/if}
        <button class="sq" aria-label={t("common.close")} onclick={onclose}><Icon name="x" size={15} /></button>
      </header>
      {#if cfg.errors.length}
        <div class="errs" role="alert">
          <b>{t("set.cfgErrors")}</b>
          {#each cfg.errors as e}<span>{errText(e)}</span>{/each}
        </div>
      {/if}
      {#if failed}<div class="errs" role="alert"><span>{failed}</span></div>{/if}

      {#if sec === "umum" && !sub}
        <section>
          <!-- FR-97: who the screens are written for; only the wording and folding change, never a safeguard -->
          <div class="row">
            <span>{t("set.general.mode")}<small>{t("set.general.modeSub")}</small></span>
            <select aria-label={t("set.general.mode")} value={ui.mode === "simple" ? "simple" : "full"} onchange={(e) => set("mode", e.currentTarget.value as Ui["mode"])}>
              <option value="simple">{t("set.general.modeSimple")}</option>
              <option value="full">{t("set.general.modeFull")}</option>
            </select>
          </div>
          <div class="row">
            <span>{t("set.general.language")}<small>{t("set.general.languageSub")}</small></span>
            <select aria-label={t("set.general.language")} value={ui.language ?? "system"} onchange={(e) => set("language", e.currentTarget.value as Ui["language"])}>
              <option value="system">{t("set.general.languageSystem")}</option>
              <option value="id">Indonesia</option>
              <option value="en">English</option>
            </select>
          </div>
        </section>
        <h4>{t("set.general.notify")}<button class="lnk" onclick={() => go("umum", "more")}>{t("set.kabar.all")}<Icon name="right" size={12} /></button></h4>
        <section>
          <div class="row">
            <span>{t("set.general.blocked")}<small>{t("set.general.blockedSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.general.blocked")} checked={cfg.values.notify.on_blocked !== false} onchange={(e) => setNotify("on_blocked", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.general.done")}<small>{t("set.general.doneSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.general.doneAria")} checked={cfg.values.notify.on_done !== false} onchange={(e) => setNotify("on_done", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.general.sound")}<small>{t("set.general.soundSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.general.soundAria")} checked={cfg.values.notify.sound !== false} onchange={(e) => setNotify("sound", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.general.long")}<small>{t("set.general.longSub")}</small></span>
            <select aria-label={t("set.general.long")} value={cfg.values.notify.long_command_secs} onchange={(e) => setNotify("long_command_secs", +e.currentTarget.value)}>
              {#each [10, 30, 60, 120, 300] as n}<option value={n}>{t("set.general.secs", { n })}</option>{/each}
            </select>
          </div>
        </section>
        {#if cfg.values.awake}
          {@const aw = cfg.values.awake}
          <h4>{t("set.awake.head")}</h4>
          {#if aw.on && awake}
            <p class="warnbox awake" class:held={awake.held} role="status">{awake.held ? tn("set.awake.held", awake.agents) + (aw.ac_only ? t("set.awake.heldAc") : ".") : aw.ac_only && !awake.ac && awake.agents ? t("set.awake.battery") : t("set.awake.idle")}</p>
          {/if}
          <section>
            <div class="row">
              <span>{t("set.awake.on")}<small>{t("set.awake.onSub")}</small></span>
              <input type="checkbox" role="switch" aria-label={t("set.awake.on")} checked={aw.on} onchange={(e) => set("on" as keyof Ui, e.currentTarget.checked as never, "awake")} />
            </div>
            <div class="row">
              <span>{t("set.awake.ac")}<small>{t("set.awake.acSub")}</small></span>
              <input type="checkbox" role="switch" aria-label={t("set.awake.ac")} checked={aw.ac_only} disabled={!aw.on} onchange={(e) => set("ac_only" as keyof Ui, e.currentTarget.checked as never, "awake")} />
            </div>
            <div class="row">
              <span>{t("set.awake.release")}<small>{t("set.awake.releaseSub")}</small></span>
              <select aria-label={t("set.awake.release")} value={aw.release_mins} disabled={!aw.on} onchange={(e) => set("release_mins" as keyof Ui, +e.currentTarget.value as never, "awake")}>
                {#each [...new Set([1, 5, 10, 30, 60, aw.release_mins])].sort((a, b) => a - b) as n}<option value={n}>{t("set.general.mins", { n })}</option>{/each}
              </select>
            </div>
          </section>
          <p class="warnbox">{t("set.awake.lid")}</p>
        {/if}
        <h4>{t("set.general.quit")}</h4>
        <section>
          <div class="row">
            <span>{t("set.general.onQuit", { key: quitKey() })}<small>{t("set.general.onQuitSub")}</small></span>
            <select aria-label={t("set.general.onQuit", { key: quitKey() })} value={ui.on_quit} onchange={(e) => set("on_quit", e.currentTarget.value as Ui["on_quit"])}>
              <option value="keep">{t("set.general.keep")}</option>
              <option value="stop">{t("set.general.stop")}</option>
            </select>
          </div>
          <div class="row">
            <span>{t("set.general.quitAll")}<small>{t("set.general.quitAllSub")}</small></span>
            <button class="mini danger" aria-label={t("set.general.quitAll")} onclick={onquitall}>{t("set.general.quitAllBtn")}</button>
          </div>
        </section>
      {:else if sec === "umum"}
        <!-- FR-119 pen 177: Umum › Kabar, every notification switch in one place; the per-kind "needs you" switches stay below -->
        <h4>{t("set.general.notify")}</h4>
        <section>
          <div class="row">
            <span>{t("set.general.blocked")}<small>{t("set.kabar.blockedSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.general.blocked")} checked={cfg.values.notify.on_blocked !== false} onchange={(e) => setNotify("on_blocked", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.general.nApprove")}<small>{t("set.general.nApproveSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.general.nApprove")} checked={cfg.values.notify.on_approve !== false} onchange={(e) => setNotify("on_approve", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.general.nFailed")}<small>{t("set.general.nFailedSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.general.nFailed")} checked={cfg.values.notify.on_failed !== false} onchange={(e) => setNotify("on_failed", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.general.nLimit")}</span>
            <input type="checkbox" role="switch" aria-label={t("set.general.nLimit")} checked={cfg.values.notify.on_limit !== false} onchange={(e) => setNotify("on_limit", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.general.done")}<small>{t("set.kabar.doneSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.general.doneAria")} checked={cfg.values.notify.on_done !== false} onchange={(e) => setNotify("on_done", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.kabar.long")}<small>{t("set.kabar.longSub")}</small></span>
            <select aria-label={t("set.kabar.long")} value={cfg.values.notify.long_command_secs} onchange={(e) => setNotify("long_command_secs", +e.currentTarget.value)}>
              {#each [10, 30, 60, 120, 300] as n}<option value={n}>{t("set.general.secs", { n })}</option>{/each}
            </select>
          </div>
        </section>
        <h4>{t("set.kabar.sounds")}</h4>
        <section>
          <div class="row">
            <span>{t("set.general.sound")}<small>{t("set.kabar.soundSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.general.soundAria")} checked={cfg.values.notify.sound !== false} onchange={(e) => setNotify("sound", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.general.soundDone")}</span>
            <input type="checkbox" role="switch" aria-label={t("set.general.soundDoneAria")} checked={cfg.values.notify.sound_done === true} onchange={(e) => setNotify("sound_done", e.currentTarget.checked)} />
          </div>
        </section>
        <h4>{t("set.kabar.helpers")}</h4>
        <section>
          <!-- FR-86: helpers an agent opened (FR-75) close after sitting quiet this long past their first reply -->
          <div class="row">
            <span>{t("set.general.helperIdle")}<small>{t("set.general.helperIdleSub")}</small></span>
            <select aria-label={t("set.general.helperIdle")} value={ui.helper_idle_close} onchange={(e) => set("helper_idle_close", +e.currentTarget.value)}>
              {#each [5, 15, 30, 60] as n}<option value={n}>{t("set.general.mins", { n })}</option>{/each}
              <option value={0}>{t("set.general.never")}</option>
            </select>
          </div>
        </section>
        <h4>{t("set.kabar.kinds")}</h4>
        <section>
          <div class="row" class:off={cfg.values.notify.on_blocked === false}>
            <span>{t("set.general.nPermission")}</span>
            <input type="checkbox" role="switch" aria-label={t("set.general.nPermission")} checked={cfg.values.notify.on_permission !== false} onchange={(e) => setNotify("on_permission", e.currentTarget.checked)} />
          </div>
          <div class="row" class:off={cfg.values.notify.on_blocked === false}>
            <span>{t("set.general.nAnswer")}</span>
            <input type="checkbox" role="switch" aria-label={t("set.general.nAnswer")} checked={cfg.values.notify.on_answer !== false} onchange={(e) => setNotify("on_answer", e.currentTarget.checked)} />
          </div>
          <div class="row" class:off={cfg.values.notify.on_blocked === false}>
            <span>{t("set.general.nPassword")}</span>
            <input type="checkbox" role="switch" aria-label={t("set.general.nPassword")} checked={cfg.values.notify.on_password !== false} onchange={(e) => setNotify("on_password", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.general.permissionBar")}<small>{t("set.general.permissionBarSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.general.permissionBar")} checked={cfg.values.notify.permission_bar !== false} onchange={(e) => setNotify("permission_bar", e.currentTarget.checked)} />
          </div>
          {#if ui.mode !== "simple"}<div class="row"><span>{t("set.general.daemon")}<small>{t("set.general.daemonSub")}</small></span><span class="m">{t("set.general.daemonState")}</span></div>{/if}
        </section>
        <h4>{t("set.diag.help")}</h4>
        <section>
          <div class="row"><span>{t("set.general.hints")}<small>{t("set.general.hintsSub")}</small></span><button class="mini" aria-label={t("set.general.hints")} onclick={onresetHints}>{t("set.general.hintsReset")}</button></div>
          <!-- FR-100: in both modes (Diagnostics is hidden in Simple) -->
          <div class="row">
            <span>{t("rep.setting")}<small>{t("rep.settingSub")}</small></span>
            <button class="mini" aria-label={t("rep.setting")} onclick={onreport}>{t("rep.title")}…</button>
          </div>
        </section>
      {:else if sec === "tampilan" && !sub}
        <h4>{t("set.look.theme")}</h4>
        <div class="themes" role="group" aria-label={t("set.look.theme")}>
          {#each ["system", "dark", "light"] as const as v}
            <button class:on={ui.theme === v} aria-pressed={ui.theme === v} onclick={() => set("theme", v)}>
              <span class="shot">{#each v === "system" ? ["dark", "light"] : [v] as s}<span class={s}><i></i><i></i><i></i></span>{/each}</span>
              {t(`set.look.theme.${v}`)}
            </button>
          {/each}
        </div>
        <h4>{t("set.look.type")}</h4>
        <section>
          <div class="row">
            <span>{t("set.look.font")}</span>
            <select aria-label={t("set.look.fontAria")} value={ui.font_family} onchange={(e) => set("font_family", e.currentTarget.value)}>
              {#each [...new Set([ui.font_family, "Hack", "SF Mono", "Menlo", "Monaco"])] as f}<option>{f}</option>{/each}
            </select>
          </div>
          <div class="row">
            <span>{t("set.look.size")}<small>{t("set.look.sizeSub", { in: combo("term.zoom.in"), out: combo("term.zoom.out"), reset: combo("term.zoom.reset") })}</small></span>
            <select aria-label={t("set.look.sizeAria")} value={ui.font_size} onchange={(e) => set("font_size", +e.currentTarget.value)}>
              {#each [10, 11, 12, 13, 14, 15, 16, 18, 20] as n}<option value={n}>{n} px</option>{/each}
            </select>
          </div>
          <div class="row">
            <span>{t("set.look.lineHeight")}</span>
            <select aria-label={t("set.look.lineHeight")} value={ui.line_height} onchange={(e) => set("line_height", +e.currentTarget.value)}>
              {#each [1.0, 1.1, 1.2, 1.3, 1.4, 1.5] as n}<option value={n}>{n.toFixed(1)}</option>{/each}
            </select>
          </div>
          <div class="row">
            <span>{t("set.look.cursor")}</span>
            <span class="seg">
              {#each ["bar", "block", "underline"] as const as v}
                <button class:on={ui.cursor === v} onclick={() => set("cursor", v)}>{t(`set.look.cursor.${v}`)}</button>
              {/each}
            </span>
          </div>
          <div class="row">
            <span>{t("set.look.blink")}</span>
            <input type="checkbox" role="switch" aria-label={t("set.look.blink")} checked={ui.cursor_blink} onchange={(e) => set("cursor_blink", e.currentTarget.checked)} />
          </div>
        </section>
        <h4>{t("set.look.panes")}</h4>
        <section>
          {#if ui.mode !== "simple"}
            <div class="row">
              <span>{t("set.look.editor")}<small>{t("set.look.editorSub")}</small></span>
              <input type="checkbox" role="switch" aria-label={t("set.look.editor")} checked={ui.input_editor} onchange={(e) => set("input_editor", e.currentTarget.checked)} />
            </div>
            <!-- FR-58 (decision 4 Nov, mockup-blok-perintah option C): one global switch for the command block timeline;
                 "ringkas output agent" tetap per profil (FR-56), bukan di grup ini -->
            <div class="row">
              <span>{t("set.look.timeline")}<small>{t("set.look.timelineSub")}</small></span>
              <input type="checkbox" role="switch" aria-label={t("set.look.timeline")} checked={ui.command_timeline} onchange={(e) => set("command_timeline", e.currentTarget.checked)} />
            </div>
          {/if}
          <div class="row">
            <span>{t("set.look.preview")}<small>{t("set.look.previewSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.look.preview")} checked={ui.sidebar_preview} onchange={(e) => set("sidebar_preview", e.currentTarget.checked)} />
          </div>
        </section>
        {@render more("set.moreIs.tampilan")}
      {:else if sec === "tampilan"}
        <h4>Terminal</h4>
        <section>
          {#if ui.mode !== "simple"}
          <div class="row">
            <span>{t("set.look.meta")}<small>{t("set.look.metaSub")}</small></span>
            <select aria-label={t("set.look.meta")} value={ui.option_as_meta} onchange={(e) => set("option_as_meta", e.currentTarget.value as Ui["option_as_meta"])}>
              <option value="left">{t("set.look.meta.left")}</option>
              <option value="right">{t("set.look.meta.right")}</option>
              <option value="both">{t("set.look.meta.both")}</option>
              <option value="none">{t("set.look.meta.none")}</option>
            </select>
          </div>
          <div class="row">
            <span>{t("set.look.scrollback")}<small>{t("set.look.scrollSub")}</small></span>
            <select aria-label={t("set.look.scrollback")} value={ui.scrollback_lines} onchange={(e) => set("scrollback_lines", +e.currentTarget.value)}>
              {#each [1000, 2000, 5000, 10000, 50000] as n}<option value={n}>{t("set.look.lines", { n: n.toLocaleString(loc()) })}</option>{/each}
            </select>
          </div>
          {/if}
          <div class="row">
            <span>{t("set.look.reader")}<small>{t("set.look.readerSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.look.reader")} checked={ui.screen_reader} onchange={(e) => set("screen_reader", e.currentTarget.checked)} />
          </div>
        </section>
        {#if ui.mode !== "simple"}
        <h4>{t("set.look.agentPanes")}</h4>
        <section>
          <div class="row">
            <span>{t("set.look.codex")}<small>{t("set.look.codexSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.look.codex")} checked={ui.codex_status} onchange={(e) => set("codex_status", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.look.ccStructured")}<small>{t("set.look.ccStructuredSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.look.ccStructured")} checked={ui.cc_structured} onchange={(e) => set("cc_structured", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.look.agyStructured")}<small>{t("set.look.agyStructuredSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.look.agyStructured")} checked={ui.agy_structured} onchange={(e) => set("agy_structured", e.currentTarget.checked)} />
          </div>
          <div class="row">
            <span>{t("set.look.ompStructured")}<small>{t("set.look.ompStructuredSub")}</small></span>
            <input type="checkbox" role="switch" aria-label={t("set.look.ompStructured")} checked={ui.omp_structured} onchange={(e) => set("omp_structured", e.currentTarget.checked)} />
          </div>
        </section>
        {/if}
      {:else if sec === "agent"}
        {#if sub === "akun"}
          <h4>{t("set.acc.title")}{#if !accOpen}<button class="mini" onclick={() => (accOpen = true)}>{t("set.acc.add")}</button>{/if}</h4>
          {#if accRows.filter((r) => !r.account.main).length === 0 && !accOpen}
            <div class="empty"><b>{t("set.acc.emptyT")}</b><span>{t("set.acc.emptyD")}</span></div>
          {/if}
        <section>
          {#each accRows as r (r.account.id)}
            <div class="row">
              <span class="grow"
                ><span class="name">{r.account.main ? t("acc.main") : r.account.name}{#if r.account.main}<span class="badge">{t("set.acc.default")}</span>{/if}</span><small
                  >{r.status.email ?? t("set.acc.noEmail")} · {r.account.dir}{r.account.model || r.account.effort
                    ? ` · ${[r.account.model, r.account.effort].filter(Boolean).join(" · ")}`
                    : ""}{r.account.main ? ` · ${t("set.acc.cantDelete")}` : ""}{usedIn(r.account) ? ` · ${t("set.acc.usedIn", { names: usedIn(r.account) })}` : ""}</small
                ></span
              >
              <span class="acts">
                {#if !r.status.used}<button class="mini" onclick={() => onlogin(r.account.id, r.account.name)}>Login</button>{/if}
                {#if !r.account.main}
                  <button class="mini pri" aria-expanded={accDetail === r.account.id} onclick={() => (accDetail = accDetail === r.account.id ? "" : r.account.id)}>{accDetail === r.account.id ? t("common.close") : t("common.edit")}</button>
                  <button class="mini" onclick={() => removeAccount(r.account.id)}>{removeAsk === r.account.id ? t("common.sure") : t("common.delete")}</button>
                {/if}
                <span class="state">{r.status.used ? t("set.acc.used") : t("set.acc.notLogged")}</span>
              </span>
            </div>
            {#if accDetail === r.account.id}
              {@const a = r.account}
              <!-- FR-61 (8), mockup-akun-setelan variant A -->
              <div class="accd">
                <span class="grp">{t("set.acc.own")} <small>{t("set.acc.ownSub")}</small></span>
                <div class="row sub">
                  <span class="grow">Model<small>{t("set.acc.modelSub")}</small></span>
                  <select aria-label={t("set.acc.modelAria", { name: a.name })} value={a.model ?? ""} onchange={(e) => updateAccount({ id: a.id, model: e.currentTarget.value })}>
                    <option value="">{t("set.acc.default.opt")}</option>{#each models as m (m)}<option value={m}>{m}</option>{/each}
                  </select>
                </div>
                <div class="row sub">
                  <span class="grow">Effort</span>
                  <select aria-label={t("set.acc.effortAria", { name: a.name })} value={a.effort ?? ""} onchange={(e) => updateAccount({ id: a.id, effort: e.currentTarget.value })}>
                    <option value="">{t("set.acc.default.opt")}</option>{#each efforts as x (x)}<option value={x}>{x}</option>{/each}
                  </select>
                </div>
                <span class="grp">{t("set.acc.follow")} <small>{t("set.acc.followSub")}</small></span>
                {#each FOLLOW as f (f.key)}
                  {@const on = f.items.every((i) => a.share.includes(i))}
                  <div class="row sub">
                    <span class="grow">{t(`set.acc.follow.${f.key}`)}<small>{t(`set.acc.follow.${f.key}Sub`)}</small></span>
                    <span class="seg" role="group" aria-label={t(`set.acc.follow.${f.key}`)}>
                      <button class:on onclick={() => !on && setFollow(a, [...f.items], true)}>{t("set.acc.follow")}</button>
                      <button class:on={!on} onclick={() => on && setFollow(a, [...f.items], false)}>{ownAsk === `${a.id}:${f.items[0]}` ? t("common.sure") : t("set.acc.ownOpt")}</button>
                    </span>
                  </div>
                  {#if ownAsk === `${a.id}:${f.items[0]}`}<span class="m">{t("set.acc.ownWarn")}</span>{/if}
                {/each}
                <div class="row sub">
                  <span class="grow">{t("set.acc.trust")}<small>{t("set.acc.trustSub")}</small></span>
                  <span class="seg" role="group" aria-label={t("set.acc.trust")}>
                    <button class:on={a.trust !== false} onclick={() => a.trust === false && updateAccount({ id: a.id, trust: true })}>{t("set.acc.follow")}</button>
                    <button class:on={a.trust === false} onclick={() => a.trust !== false && updateAccount({ id: a.id, trust: false })}>{t("set.acc.ownOpt")}</button>
                  </span>
                </div>
                <span class="grp">{t("set.acc.always")} <small>{t("set.acc.alwaysSub")}</small></span>
                <div class="row sub"><span class="grow">🔒 {t("set.acc.login")}<small>{t("set.acc.loginSub")}</small></span></div>
                <div class="row sub"><span class="grow">🔒 {t("set.acc.connectors")}<small>{t("set.acc.connectorsSub")}</small></span></div>
                <div class="row sub"><span class="grow">🔒 {t("set.acc.history")}<small>{t("set.acc.historySub")}</small></span></div>
              </div>
            {/if}
          {/each}
          {#if removeAsk}<span class="m">{t("set.acc.removeWarn")}</span>{/if}
          {#if accErr}<span class="m err" role="alert">{accErr}</span>{/if}
          {#if accOpen}
          <div class="form">
            <label>{t("set.acc.formName")} <input bind:value={accForm.name} placeholder={t("set.acc.formNamePh")} /></label>
            <label>{t("set.prof.folder")} <small>{t("set.acc.formDirSub")}</small><input bind:value={accForm.dir} placeholder={`~/.claude-${slug(accForm.name) || t("set.acc.formDirPh")}`} spellcheck="false" /></label>
            <span class="lbl">{t("set.acc.bring")} <small>{t("set.acc.bringSub")}</small></span>
            {#each shareOpts as s (s)}
              <label class="inline"><input type="checkbox" role="switch" checked={accForm.share.includes(s)} onchange={(e) => (accForm.share = e.currentTarget.checked ? [...accForm.share, s] : accForm.share.filter((x) => x !== s))} /> {s === "projects" ? t("set.acc.projects") : s}</label>
            {/each}
            {#if accForm.error}<span class="m err" role="alert">{accForm.error}</span>{/if}
            {#if accForm.info}<span class="m">{accForm.info}</span>{/if}
            <span class="acts"><button class="mini" onclick={() => (accOpen = false)}>{t("common.cancel")}</button><button class="mini" disabled={!accForm.name.trim()} onclick={createAccount}>{t("set.acc.create")}</button></span>
          </div>
          {/if}
        </section>
        {:else if sub === "addon"}
          <!-- Gembala.pen 32 (FR-78): add-ons per launch; agent config isn't touched (SEC-15) -->
          <h4>{ui.mode === "simple" ? t("set.addon.titleS") : t("set.addon.plugins")}<span class="hint">{ui.mode === "simple" ? t("set.addon.pluginsHintS") : t("set.addon.pluginsHint")}</span><button class="mini" onclick={addPlugin}>{t("set.addon.addPlugin")}</button></h4>
          <section>
            {#each addons.plugins as p (p.id)}
              <div class="row">
                <span class="grow">{p.id}<small>{p.path}{p.scope === "workspaces" ? ` · ${p.workspaces.length ? t("set.addon.onlyIn", { names: p.workspaces.map(wsName).join(", ") }) : t("set.addon.noWs")}` : ""}</small></span>
                <span class="acts">
                  <span class="seg" role="group" aria-label="Plugin {p.id}">
                    {#each ["off", "all", "workspaces"] as const as v (v)}
                      <button class:on={p.scope === v} onclick={() => p.scope !== v && plugin({ id: p.id, scope: v })}>{t(`set.addon.scope.${v}`)}</button>
                    {/each}
                  </span>
                  <button class="mini" aria-label={t("set.addon.remove", { id: p.id })} onclick={() => plugin({ id: p.id, remove: true })}>×</button>
                </span>
              </div>
              {#if p.scope === "workspaces"}
                <div class="form">
                  {#each workspaces as w (w.id)}
                    <label class="inline"><input type="checkbox" role="switch" checked={p.workspaces.includes(w.id)}
                      onchange={(e) => plugin({ id: p.id, workspaces: e.currentTarget.checked ? [...p.workspaces, w.id] : p.workspaces.filter((x) => x !== w.id) })} /> {w.name}</label>
                  {/each}
                </div>
              {/if}
            {:else}
              <div class="row"><span>{t("set.addon.none")}<small>{t("set.addon.noneSub")}</small></span></div>
            {/each}
          </section>
          {#if addonErr}<span class="m err" role="alert">{addonErr}</span>{/if}
          <h4>{t("set.addon.mcp")}<span class="hint">{t("set.addon.mcpHint")}</span></h4>
          <section>
            {#each workspaces as w (w.id)}
              {@const m = addons.mcp.find((x) => x.workspace === w.id)}
              <div class="row">
                <span class="grow">{w.name}<small>{m ? `${m.servers.join(", ") || t("set.addon.noServers")} · ${m.strict ? t("set.addon.strictOn") : t("set.addon.strictOff")}` : (ui.mode === "simple" ? t("set.addon.globalOnlyS") : t("set.addon.globalOnly"))}</small></span>
                {#if mcpEdit?.ws !== w.id}<button class="mini" onclick={() => openMcp(w.id)}>{m ? t("common.edit") : t("set.addon.setUp")}</button>{/if}
              </div>
              {#if mcpEdit?.ws === w.id}
                <div class="row col">
                  <small>{ui.mode === "simple" ? t("set.addon.mcpFormatS", { env: "${ENV_NAME}" }) : t("set.addon.mcpFormat", { env: "${ENV_NAME}" })}</small>
                  <textarea class="tin mono" rows="8" spellcheck="false" aria-label={t("set.addon.mcpAria", { name: w.name })} bind:value={mcpEdit.text}></textarea>
                  <label class="inline"><input type="checkbox" role="switch" bind:checked={mcpEdit.strict} /> {t("set.addon.strict")} <small>{t("set.addon.strictSub")}</small></label>
                  {#if mcpEdit.error}<span class="m err" role="alert">{mcpEdit.error}</span>{/if}
                  <span class="acts">
                    {#if mcpEdit.had}<button class="mini" onclick={() => saveMcp(true)}>{t("set.addon.turnOff")}</button>{/if}
                    <button class="mini" onclick={() => (mcpEdit = null)}>{t("common.cancel")}</button>
                    <button class="mini pri" onclick={() => saveMcp()}>{t("common.save")}</button>
                  </span>
                </div>
              {/if}
            {:else}
              <div class="row"><span>{t("set.addon.noWorkspaces")}</span></div>
            {/each}
          </section>
          <h4>{t("set.addon.tokens")}{#if ui.mode !== "simple"}<span class="hint">{t("set.addon.tokensHint")}</span>{/if}</h4>
          <section>
            <div class="row">
              <span>RTK<small>{rtk === undefined ? t("set.agent.checking") : rtk ? t("set.addon.rtkOn", { v: rtk }) : t("set.addon.rtkOff")}</small></span>
              <span class="state">{rtk ? `✓ ${t("set.agent.installed")}` : rtk === null ? `✗ ${t("set.agent.missing")}` : ""}</span>
            </div>
          </section>
          <h4>{t("set.addon.others")}</h4>
          <section>
            <div class="row"><span>Codex<small>{ui.mode === "simple" ? t("set.addon.codexSubS") : t("set.addon.codexSub")}</small></span><span class="state">{t("set.addon.partial")}</span></div>
            <div class="row"><span>Oh My Pi · OpenCode<small>{t("set.addon.noFlag")}</small></span><span class="state">{t("set.addon.unsupported")}</span></div>
          </section>
          <p class="warnbox">⚠ {t("set.addon.warn")}</p>
        {:else if profAgent}
          <!-- pen 115: one agent's profiles, one open at a time -->
          {#if !profMore}
          <div class="profs">
            {#if profs.length > 1}
              <span class="seg" role="group" aria-label={t("set.prof.title")}>
                {#each profs as p (p.id)}<button class:on={form?.id === p.id && !form.isNew} aria-pressed={form?.id === p.id && !form.isNew} onclick={() => edit(p)}>{p.name}</button>{/each}
              </span>
            {/if}
            <span class="acts">
              {#if form && !form.isNew}<button class="mini" onclick={() => { const p = profs.find((x) => x.id === form?.id); if (p) edit(p, true); }}>{t("set.prof.duplicate")}</button>{/if}
              <button class="mini" onclick={blank}>{t("set.prof.add")}</button>
            </span>
          </div>
          {/if}
          {@render editor()}
          {#if ui.mode !== "simple" && !profMore}<p class="note">
            {t("set.prof.note1")} <code>[[profile]]</code>{t("set.prof.note2")} <code>op://…</code> {t("common.or")}
            <code>keychain:service/{t("set.prof.secretAcct")}</code> {t("set.prof.note3")} <code>secret_env</code>.
          </p>{/if}
        {:else}
          <h4>{t("set.agent.installedH")}<span class="hint">{t("set.agent.installedHint")}</span>
            <button class="mini" disabled={detecting} onclick={() => detect(true)}>{detecting ? t("set.agent.checkingBtn") : t("set.agent.recheck")}</button></h4>
          <section>
            {#each agents as a (a.agent)}
              {@const n = cfg.values.profiles.filter((p) => p.agent === a.agent).length}
              <div class="row lead">
                <AgentBox agent={a.agent} big off={!a.installed} />
                <span class="grow"
                  >{a.name}<small
                    >{a.installed
                      ? ui.mode === "simple" ? (a.tested ? "" : t("set.agent.untestedS")) : `${a.version ?? t("set.agent.noVersion")} · ${a.tested ? t("set.agent.tested") : t("set.agent.untested")}${HOOK[a.agent] ? ` · ${tOr(HOOK[a.agent], HOOK[a.agent])}` : ""}`
                      : ui.mode === "simple" ? t("set.agent.notYet") : t("set.agent.notFound", { install: a.install })}</small
                  ></span
                >
                <span class="acts">
                  {#if !a.installed && a.install}
                    <!-- FR-99 P1: a way forward instead of a bare command line -->
                    <button class="mini" onclick={() => oninstall(a)}>{t("wel.install")}</button>
                    <button class="mini" onclick={() => navigator.clipboard?.writeText(a.install).catch(() => {})}>{t("wel.copy")}</button>
                    {@const guide = onguide?.(a.agent)}
                    {#if guide}<button class="mini" onclick={guide}>{t("wel.guide")} ↗</button>{/if}
                  {/if}
                  <span class="state" class:warn={a.installed && !a.tested}>{a.installed ? (a.tested ? `✓ ${t("set.agent.installed")}` : `! ${t("set.agent.notTried")}`) : `✗ ${t("set.agent.missing")}`}</span>
                  {#if n}<button class="mini" aria-label={`${t("set.prof.title")} ${a.name}`} onclick={() => go("agent", `prof:${a.agent}`)}>{tn("set.prof.n", n)}<Icon name="right" size={13} /></button>{/if}
                </span>
              </div>
            {:else}
              <div class="row"><span>{t("set.agent.checkingBtn")}</span></div>
            {/each}
          </section>
          {#if agents.length}
            <!-- profiles that run no agent we look for: the plain shell and the user's own commands -->
            <h4>{t("set.prof.others")}</h4>
            <section>
              {#each [...new Set(cfg.values.profiles.map((p) => p.agent))].filter((x) => !agents.some((a) => a.agent === x)) as x (x)}
                {@const list = cfg.values.profiles.filter((p) => p.agent === x)}
                {@render link(list.map((p) => p.name).join(", "), list[0].command || "$SHELL -l", () => go("agent", `prof:${x}`))}
              {/each}
            </section>
          {/if}
          <h4>{t("set.agent.extras")}</h4>
          <section>
            {@render link(t("set.acc.title"), t("set.acc.hint"), () => go("agent", "akun"), String(accRows.length || ""))}
            {@render link(t("set.nav.addon"), t("set.desc.agent.addon"), () => go("agent", "addon"), String(addons.plugins.length + addons.mcp.length || ""))}
          </section>
          <p class="note">{t("set.agent.intro")}</p>
        {/if}
      {:else if sec === "pintasan"}
        {#if keyErrors.length}
          <div class="errs" role="alert">
            <b>{t("set.keys.problems")}</b>
            {#each keyErrors as e}<span>{e}</span>{/each}
          </div>
        {/if}
        <!-- FR-39: grouped like the menu; Tab 1–9 on one row; action id in the tooltip -->
        <div class="kcols">
        {#each GROUPS as [prefix, title]}
          <div>
          <h4>{t(title)}</h4>
          <section>
            {#each keys.filter(([id]) => id.startsWith(prefix) && !/^tab\.goto\.[2-9]$/.test(id)) as [id, label, key] (id)}
              {@const goto = id === "tab.goto.1"}
              {@const custom = Object.values(cfg.values.keys ?? {}).includes(id)}
              <div class="krow" title={id}>
                <span class="klabel">{goto ? t("set.keys.goto") : label}</span>
                {#if keyEdit?.id === id}
                  <!-- svelte-ignore a11y_autofocus -->
                  <input class="keyin" bind:value={keyEdit.combo} autofocus aria-label={t("set.keys.comboAria", { label })} spellcheck="false" placeholder={t("set.keys.comboPh", { example: isMac ? "cmd+shift+d" : "ctrl+shift+d" })}
                    onkeydown={(e) => {
                      if (e.key === "Enter") saveKey(id, keyEdit?.combo ?? "");
                      if (e.key === "Escape") (e.stopPropagation(), (keyEdit = null));
                    }} />
                {:else}
                  {#if custom}<button class="link" title={t("set.keys.defaultTip")} onclick={() => saveKey(id, "")}>{t("set.acc.default.opt")}</button>{/if}
                  {#if goto}<span class="caps">{@render caps(combo("tab.goto.1"))}<span class="m">–</span><kbd>9</kbd></span>
                  {:else}<button class="caps" class:custom aria-label={t("set.keys.change", { label })} onclick={() => (keyEdit = { id, combo: key.toLowerCase() })}>{#if key}{@render caps(pretty(key))}{:else}<kbd>—</kbd>{/if}</button>{/if}
                {/if}
              </div>
            {/each}
          </section>
          </div>
        {/each}
        <div>
        <h4>{t("set.keys.other")}</h4>
        <section>
          <div class="krow"><span class="klabel">{t("set.keys.copyPaste")}</span><span class="caps">{@render caps(keyText("Cmd+C"))}<span class="m">/</span>{@render caps(keyText("Cmd+V"))}</span></div>
          <div class="krow"><span class="klabel">{t("set.title")}</span><span class="caps">{@render caps(keyText("Cmd+,"))}</span></div>
          <div class="krow"><span class="klabel">{t("set.keys.rest")}</span><span class="m">{t("set.keys.restTo")}</span></div>
        </section>
        </div>
        </div>
        <p class="note">
          {#if isMac}{t("set.keys.note1")} <code>cmd</code>{:else}{t("set.keys.note1_linux", { mod: modLabel() })}{/if}. {t("set.keys.note2")}
          {#if ui.mode !== "simple"}<code>[keys]</code> {t("set.keys.note3")} <code>"{isMac ? "cmd+t" : "ctrl+shift+t"}" = "pane.split.right"</code>{t("set.keys.note4")}{/if}
        </p>
      {:else if sec === "toolbar"}
        <!-- FR-55: drag chips to reorder or switch sides; × removes; available chips can be added back -->
        <h4>{t("set.tb.result")}</h4>
        <div class="tbshow" aria-hidden="true">
          <span>✻ …</span>
          <div><b>shell-6</b>{#each tb.left as c (c)}<span>{tOr(`toolbar.chip.${c}`, c)}</span>{/each}<i></i>{#each tb.right as c (c)}<span>{tOr(`toolbar.chip.${c}`, c)}</span>{/each}</div>
        </div>
        <div>
          {#each ["left", "right"] as const as z (z)}
            <div>
              <h4>{t(`set.tb.${z}`)}</h4>
              <div class="tbzone" data-tbz={z} role="list" aria-label={t("set.tb.zoneAria", { side: t(`set.tb.${z}`) })}>
                {#each tb[z as Zone] as c, i (c)}
                  <span class="tbchip" class:lift={tbDrag?.z === z && tbDrag.i === i} data-tbz={z} data-tbi={i} role="listitem"
                    onpointerdown={(e) => tbStart(e, z as Zone, i)}>
                    {tOr(`toolbar.chip.${c}`, c)}
                    <button class="tbx" aria-label={t("set.tb.remove", { chip: tOr(`toolbar.chip.${c}`, c) })} onclick={() => saveTb({ ...tb, [z]: tb[z as Zone].filter((x) => x !== c) })}>×</button>
                  </span>
                {:else}
                  <span class="m">{t("set.tb.empty")}</span>
                {/each}
              </div>
            </div>
          {/each}
        </div>
        <h4>{t("set.tb.spare")}</h4>
        <div class="tbzone">
          {#each spare as c (c)}
            <button class="tbchip" onclick={() => saveTb({ ...tb, left: [...tb.left, c] })}>{tOr(`toolbar.chip.${c}`, c)} <span class="m">＋</span></button>
          {:else}
            <span class="m">{t("set.tb.allUsed")}</span>
          {/each}
        </div>
        <div class="foot"><p class="note">{t("set.tb.note")}</p><button class="mini" onclick={() => saveTb(TB_DEFAULT)}>{t("set.prof.reset")}</button></div>
      {:else if sec === "harness"}
        {#if review}
          <!-- pen 21: what gets saved is exactly this text (hash), nothing else -->
          {@const lines = lineDiff(review.current, review.text)}
          <h4>{t("hn.set.reviewTitle", { id: review.id.endsWith(".toml") ? review.id : `${review.id}.toml` })}{#if review.who}<span class="hint">{t("hn.set.by", { who: review.who })}</span>{/if}
            {#if review.draft}<button class="mini" onclick={() => review?.draft && onpane(review.draft.pane)}>{t("hn.set.openPane")}</button>{/if}</h4>
          {#if review.ask}<blockquote class="rask">💬 {review.ask}</blockquote>{/if}
          {#if review.full}<span class="seg rview"><button class:on={!reviewToml} onclick={() => (reviewToml = false)}>{t("hn.sumShort")}</button><button class:on={reviewToml} onclick={() => (reviewToml = true)}>{t("hn.sumToml")}</button></span>{/if}
          {#if review.full && !reviewToml}<RecipeSummary recipe={review.full} names={Object.fromEntries((cfg?.values.profiles ?? []).map((p) => [p.agent, p.name]))} />
          {:else}
            <pre class="rdiff">{#each lines as l, i (i)}<span class={l.t === "+" ? "add" : l.t === "-" ? "del" : ""}>{l.t} {l.s}
</span>{/each}</pre>
          {/if}
          <section>
            {#if review.errors.length}
              {#each review.errors as e}<div class="row"><span class="bad">✕ {errText(e)}</span></div>{/each}
            {:else}
              <div class="row"><span class="ok">✓ {t("hn.set.schemaOk")}</span></div>
            {/if}
            {#each review.warnings as w}<div class="row"><span>! {errText(w)}</span></div>{/each}
          </section>
          <p class="note">{review.draft?.kind === "config" ? t("hn.set.saveNoteCfg") : t("hn.set.saveNote")}</p>
          <div class="acts">
            {#if review.draft}<button class="mini" onclick={() => review && ((ai = { target: review.draft?.kind ?? "recipe", id: review.draft?.kind === "config" ? "" : review.id, fresh: "", ask: review.ask ?? "", profile: agentProfiles[0]?.id ?? "", model: "", section: "", file: "AGENTS.md" }), (review = null))}>{t("hn.set.editNeed")}</button>{/if}
            <button class="mini" onclick={() => (review?.draft && ondraft(review.draft.draft), (review = null))}>{review.draft ? t("hn.set.reject") : t("common.cancel")}</button>
            <button class="mini pri" disabled={review.errors.length > 0} onclick={approveReview}>{review.draft ? t("hn.set.approveSave") : t("hn.set.approve")}</button>
          </div>
        {:else if sub}
          <!-- pen 118: when a step moves to its backup agent, and what it may cost -->
          <h4>{t("hn.set.fallback")}</h4>
          <section role="group" aria-label={t("hn.set.fallback")}>
            {#each ["limit", "exit", "timeout", "unknown"] as k}
              <div class="row"><span>{t(`hn.set.fb.${k}` as "hn.set.fb.exit")}{#if k === "limit"}<small>{t("hn.set.limitOff")}</small>{/if}</span>
                <input type="checkbox" role="switch" aria-label={t(`hn.set.fb.${k}` as "hn.set.fb.exit")} checked={hn.fallback_on.includes(k)}
                  onchange={() => setHn("fallback_on", hn.fallback_on.includes(k) ? hn.fallback_on.filter((x) => x !== k) : [...hn.fallback_on, k])} /></div>
            {/each}
          </section>
          <h4>{t("hn.set.cost")}</h4>
          <section>
            <div class="row"><span>{t("hn.set.saver")}<small>{t("hn.set.saverSub")}</small></span>
              <input type="checkbox" role="switch" aria-label={t("hn.set.saver")} checked={hn.token_saver} onchange={(e) => setHn("token_saver", e.currentTarget.checked)} /></div>
          </section>
          <h4>{t("hn.set.notify")}</h4>
          <section>
            <div class="row"><span>{t("hn.set.nBlocked")}<small>{t("hn.set.nBlockedSub")}</small></span>
              <input type="checkbox" role="switch" aria-label={t("hn.set.nBlocked")} checked={hn.notify_blocked} onchange={(e) => setHn("notify_blocked", e.currentTarget.checked)} /></div>
          </section>
          <p class="note">{t("hn.set.subNote")}</p>
        {:else}
          {#if drafts.length}
            <h4>{t("hn.set.drafts")}</h4>
            <section>
              {#each drafts as d (d.draft)}
                <div class="row">
                  <span>{d.id}<small>{t("hn.set.by", { who: d.who })} · {d.ready ? t("hn.set.ready") : t("hn.set.waiting")}</small></span>
                  <span class="acts"><button class="mini" onclick={() => onpane(d.pane)}>{t("hn.set.openPane")}</button>
                    <button class="mini pri" disabled={!d.ready} onclick={() => reviewDraft(d)}>{t("hn.set.review")}</button></span>
                </div>
              {/each}
            </section>
          {/if}
          <h4>{t("hn.set.recipes")}<span class="hint">{t("hn.set.where")}</span>
            <button class="mini" onclick={() => reveal("recipes")}>{t("hn.set.showFolder")}</button>
            <button class="mini" onclick={() => openAi()}>{t("hn.set.newAi")}</button>
            <button class="mini pri" onclick={openTemplates}>{t("rb.new")}</button></h4>
          {#if tpls}
            <section>
              <div class="row"><span>{t("rb.newFrom")}</span></div>
              {#each tpls as tp (tp.id)}
                <div class="row"><span>{tp.recipe.name}<small class="chain">{tp.recipe.steps.map((x) => x.name || x.id).join(" → ")}</small></span>
                  <span class="acts"><button class="mini pri" onclick={() => onbuilder("", tp.id)}>{t("rb.edit")}…</button></span></div>
              {/each}
            </section>
          {/if}
          <section>
            {#each recipes as r (r.id)}
              <div class="row">
                <span>{r.recipe?.name || r.id} <span class="st {r.status}">{tOr(`hn.set.st.${r.status}`, r.status)}</span>{#if r.last_used}<span class="st">· {t("hn.set.used", { at: usedAt(r.last_used) })}</span>{/if}<small class="chain">{chain(r)}</small></span>
                {#if delAsk === r.id}
                  <span class="acts">{t("hn.set.delAsk")} <button class="mini" onclick={() => (delAsk = "")}>{t("common.cancel")}</button>
                    <button class="mini danger" onclick={() => ((delAsk = ""), recipeAct("recipe.delete", { id: r.id }))}>{t("hn.set.delete")}</button></span>
                {:else}
                  <span class="acts">
                    {#if r.status === "changed" || r.status === "needs_approval"}<button class="mini pri" onclick={() => reviewFile(r.id)}>{t("hn.set.review")}…</button>{/if}
                    <button class="mini" onclick={() => onbuilder(r.id)}>{t("rb.edit")}</button>
                    <button class="mini" onclick={() => openAi(r.id)}>{t("hn.set.editAi")}</button>
                    <button class="mini" onclick={() => duplicate(r.id)}>{t("hn.set.dup")}</button>
                    <button class="mini" onclick={() => (delAsk = r.id)}>{t("hn.set.delete")}</button>
                  </span>
                {/if}
              </div>
            {:else}
              <div class="row"><span>{t("common.loading")}</span></div>
            {/each}
          </section>
          <!-- pen 35: values a new recipe gets when it leaves them out ([harness] in config.toml) -->
          <h4>{t("hn.set.defaults")}<span class="hint">{t("hn.set.defaultsSub")}</span></h4>
          <section>
            <div class="row"><span>{t("hn.set.rounds")}<small>{t("hn.set.roundsSub")}</small></span>
              <select aria-label={t("hn.set.rounds")} value={hn.max_rounds} onchange={(e) => setHn("max_rounds", +e.currentTarget.value)}>
                {#each [0, 1, 2, 3] as n}<option value={n}>{n}</option>{/each}
              </select></div>
            <div class="row"><span>{t("hn.set.total")}</span>
              <select aria-label={t("hn.set.total")} value={hn.total_mins} onchange={(e) => setHn("total_mins", +e.currentTarget.value)}>
                {#each [30, 60, 90, 120] as m}<option value={m}>{m < 60 ? t("hn.set.mins", { n: m }) : t("hn.set.hours", { n: m / 60 })}</option>{/each}
              </select></div>
            <div class="row"><span>{t("hn.set.planGate")}<small>{t("hn.set.planGateSub")}</small></span>
              <input type="checkbox" role="switch" aria-label={t("hn.set.planGate")} checked={hn.plan_gate} onchange={(e) => setHn("plan_gate", e.currentTarget.checked)} /></div>
            {@render link(t("set.more"), t("set.moreIs.harness"), () => go("harness", "more"))}
          </section>
          <h4>{t("hn.set.notify")}</h4>
          <section>
            <div class="row"><span>{t("hn.set.nGate")}</span>
              <input type="checkbox" role="switch" aria-label={t("hn.set.nGate")} checked={hn.notify_gate} onchange={(e) => setHn("notify_gate", e.currentTarget.checked)} /></div>
            <div class="row"><span>{t("hn.set.nDone")}</span>
              <input type="checkbox" role="switch" aria-label={t("hn.set.nDone")} checked={hn.notify_done} onchange={(e) => setHn("notify_done", e.currentTarget.checked)} /></div>
          </section>
          <h4>{t("hn.set.hard")}<span class="hint">{t("hn.set.hardSub")}</span></h4>
          <p class="warnbox">{t("hn.set.hardText")}</p>
        {/if}
      {:else if sec === "proses"}
        <!-- pen 69: the total first, one stretch per pane, Gembala's own part last -->
        {@const hue = ["var(--tx-claude)", "var(--tx-green)", "var(--tx-purple)", "var(--tx-blue)", "var(--tx-amber)"]}
        {@const own = procs.filter((p) => p.role !== "pane")}
        {@const parts = ramParts(paneGroups.map((g) => ({ name: g.name, rss: g.rss, cpu: g.cpu })), { rss: own.reduce((s, p) => s + p.rss_kb, 0), cpu: own.reduce((s, p) => s + p.cpu, 0) })}
        {@const hues = ramHues(heldHue, parts.filter((p) => p.kind === "pane").map((p) => p.name))}
        {@const colour = (p: RamPart, i: number) => (p.kind === "pane" ? hue[hues[i]] : p.kind === "rest" ? "color-mix(in srgb, var(--muted) 45%, transparent)" : "var(--dot-idle)")}
        {#if procs.length}<section class="sumup">
          <div><b>{size(total.rss)}</b><small>RAM</small><b>{total.cpu.toFixed(1)}%</b><small>CPU</small>{#if macUsed}<span class="ofmac">{t("set.proc.ofMac", { used: gbs(macUsed) })}</span>{/if}</div>
          <!-- the stretches repeat the named buttons below for the mouse; the keyboard and a screen reader use the names -->
          <div class="stack">{#each parts as p, i}<button class="seg" bind:this={segs[i]} class:dimmed={hot !== null && hot !== i} tabindex="-1" aria-hidden="true" style:flex-grow={p.rss} style:background={colour(p, i)}
            onmouseenter={() => heat(i)} onmouseleave={() => heat(null)} onclick={() => showPart(p)}></button>{/each}
            {#if hot !== null && parts[hot]}
              {@const p = parts[hot]}
              <div class="ptip" style:left="{hotX}px" role="presentation">
                <b>{partName(p)}{#if p.kind === "pane" && paneTitle[p.name]}<small>{p.name}</small>{/if}</b>
                <span>RAM<i>{t("set.proc.tipRam", { ram: mb(p.rss), pct: pct(p) })}</i></span>
                <span>CPU<i>{p.cpu.toFixed(1)}%</i></span>
                <small>{t("set.proc.tipClick")}</small>
              </div>
            {/if}
          </div>
          <div class="keyline">{#each parts as p, i}<button class:dimmed={hot !== null && hot !== i} aria-label={partTip(p)}
            onmouseenter={() => heat(i)} onmouseleave={() => heat(null)} onfocus={() => heat(i)} onblur={() => heat(null)} onclick={() => showPart(p)}><i style:background={colour(p, i)}></i><span>{partName(p)}</span><small>{mb(p.rss)}</small></button>{/each}</div>
        </section>{/if}
        <section data-own>
          {#each procs.filter((p) => p.role !== "pane") as p (p.pid)}
            <div class="row">
              <span>{tOr(`set.proc.role.${p.role}`, p.role)} · <code>{p.name}</code><small>{tOr(`set.proc.role.${p.role}Sub`, "")}</small></span>
              <span class="m">PID {p.pid} · {mb(p.rss_kb)} · CPU {p.cpu.toFixed(1)}%</span>
            </div>
          {:else}
            <div class="row"><span>{t("common.loading")}</span></div>
          {/each}
          <div class="row">
            <span>{t("set.proc.total")}<small>{t("set.proc.totalSub")}</small></span>
            <span class="m">{mb(procs.filter((p) => p.role !== "pane").reduce((s, p) => s + p.rss_kb, 0))}</span>
          </div>
        </section>
        <h4 class="colhead">{t("set.proc.panes")} <small>{t("set.proc.sum")} {mb(paneGroups.reduce((s, g) => s + g.rss, 0))}</small><span class="m cols"><i>CPU</i><i>RAM</i></span></h4>
        <section>
          {#each paneGroups as g (g.name)}
            {@const open = openGroups.includes(g.name)}
            <button class="row grp" data-g={g.name} aria-expanded={open} onclick={() => (openGroups = open ? openGroups.filter((x) => x !== g.name) : [...openGroups, g.name])}>
              <span>{open ? "▾" : "▸"} {titleOf(g.name)}<small>{paneTitle[g.name] ? `${g.name} · ` : ""}{g.run || t("set.proc.idleShell")}</small></span>
              <span class="m cols"><i>{g.cpu.toFixed(1)}%</i><i>{mb(g.rss)}</i></span>
            </button>
            {#if open}
              {#each g.ps as p (p.pid)}
                <div class="row sub">
                  <span><code>{p.name}</code></span>
                  <span class="m">PID {p.pid} · {mb(p.rss_kb)} · CPU {p.cpu.toFixed(1)}%</span>
                </div>
              {/each}
            {/if}
          {:else}
            <div class="row"><span>{t("msg.noPanes")}</span></div>
          {/each}
        </section>
        <section>
          {#if stopAsk}
            <div class="row" role="alert">
              <span>{t("set.proc.stopAsk")}</span>
              <span><button class="mini" onclick={() => (stopAsk = false)}>{t("common.cancel")}</button> <button class="mini" onclick={async () => (await call("daemon.stop").catch(() => {}), await invoke("quit"))}>{t("common.stop")}</button></span>
            </div>
          {:else}
            <div class="row">
              <span>{t("set.general.stop")}<small>{t("set.proc.stopSub")}</small></span>
              <button class="mini danger" aria-label={t("set.general.stop")} onclick={() => (stopAsk = true)}>{t("set.general.quitAllBtn")}</button>
            </div>
          {/if}
        </section>
        <p class="note">{t("set.proc.note")}</p>
      {:else if sec === "telegram"}
        <!-- Gembala.pen 39/40, FR-80: own bot, no server in between; token in telegram.json (SEC-36), snippets SEC-37 -->
        {#if tgLinked}
          <section>
            <div class="row">
              <span>{t("set.tg.on", { bot: tg.bot || "bot" })}<small>{tg.state === "on" ? t("set.tg.bound", { name: tg.name }) : errText(tg.error || "offline")}</small></span>
              <button class="mini danger" onclick={tgUnpair}>{tgDrop ? t("set.tg.unpairSure") : t("set.tg.unpair")}</button>
            </div>
          </section>
          <h4>{t("set.tg.when")}</h4>
          <section>
            <div class="row">
              <span>{t("set.tg.away")}<small>{t("set.tg.awaySub")}</small></span>
              <select aria-label={t("set.tg.away")} value={cfg.values.telegram?.away_idle_mins ?? 5} onchange={(e) => setTg("away_idle_mins", +e.currentTarget.value)}>
                {#each [1, 5, 10, 30] as n}<option value={n}>{t("set.tg.mins", { n })}</option>{/each}
              </select>
            </div>
            <div class="row">
              <span>{t("set.tg.kinds")}<small>{t("set.tg.kindsSub")}</small></span>
              <button class="mini" onclick={() => go("umum")}>{t("set.tg.kindsBtn")}</button>
            </div>
          </section>
          <h4>{t("set.tg.snip")}<span class="hint">{t("set.tg.snipHint")}</span></h4>
          <section>
            <div class="row">
              <span>{t("set.tg.snipOn")}<small>{t("set.tg.snipOnSub")}</small></span>
              <input type="checkbox" role="switch" aria-label={t("set.tg.snipOn")} checked={cfg.values.telegram?.snippet ?? true} onchange={(e) => setTg("snippet", e.currentTarget.checked)} />
            </div>
            {#if workspaces.length}
              <div class="row col">
                <span>{t("set.tg.skip")}<small>{t("set.tg.skipSub")}</small></span>
                <div class="tgws" role="group" aria-label={t("set.tg.skip")}>
                  {#each workspaces as w (w.id)}<button class="mini" class:on={tgSkipped(w.name)} aria-pressed={tgSkipped(w.name)} onclick={() => tgSkip(w.name)}>{w.name}</button>{/each}
                </div>
              </div>
            {/if}
          </section>
          <h4>{t("set.tg.cmds")}</h4>
          <section>
            {#each TG_CMDS as k}
              <div class="row"><span class="m nowrap">{t(`set.tg.cmd.${k}`)}</span><span class="state">{t(`set.tg.cmd.${k}Sub`)}</span></div>
            {/each}
          </section>
          <p class="note">{t("set.tg.cant")}</p>
          <p class="warnbox">⚠ {t("set.tg.riskOn")}</p>
        {:else}
          <p class="note">{t("set.tg.intro")}</p>
          <section>
            <div class="row">
              <span>1 · {t("set.tg.s1")}<small>{t("set.tg.s1Sub")}</small></span>
              <button class="mini" onclick={() => invoke("open_url", { url: "https://t.me/BotFather" })}>{t("set.tg.botfather")}</button>
            </div>
            <div class="row col">
              <span>2 · {t("set.tg.s2")}<small>{t("set.tg.s2Sub")}</small></span>
              <div class="tgrow">
                <input class="tin mono" type="password" bind:value={tgToken} placeholder="8123456789:AA…" spellcheck="false" autocomplete="off" aria-label={t("set.tg.s2")} />
                <button class="mini pri" disabled={!tgToken.trim() || tgBusy} onclick={tgPair}>{tgBusy ? t("set.tg.checking") : t("set.tg.check")}</button>
              </div>
            </div>
            <div class="row col">
              <span>3 · {t("set.tg.s3")}<small>{tg.state === "pairing" && tg.link ? t("set.tg.s3Sub", { bot: tg.bot }) : t("set.tg.s3Wait")}</small></span>
              {#if tg.state === "pairing" && tg.link}
                <div class="tgrow">
                  <span class="m tgcode">/start {tg.code}</span>
                  <button class="mini" onclick={() => invoke("copy_text", { text: `/start ${tg.code}` })}>{t("set.tg.copy")}</button>
                  <button class="mini pri" onclick={() => invoke("open_url", { url: tg.link })}>{t("set.tg.open")}</button>
                </div>
                <small class="m">{t("set.tg.waiting", { n: Math.ceil((tg.code_secs ?? 600) / 60) })}</small>
              {:else if tg.state === "pairing"}
                <small class="m">{t("set.tg.expired")}</small>
              {/if}
            </div>
          </section>
          {#if tgErr || tg.error}<span class="m err" role="alert">{tgErr || errText(tg.error)}</span>{/if}
          <p class="warnbox">⚠ {t("set.tg.risk")}</p>
        {/if}
      {:else if sec === "apps"}
        <!-- FR-121 pen 155, TECH 75 (user's pick B): Gembala Chat isn't built yet (FR-122), so its switch and the "Chat"
             choice are locked and Terminal stays on; flip CHAT_BUILT when the second app ships -->
        {@const CHAT_BUILT = false}
        <h4>{t("set.apps.shown")}</h4>
        <section>
          {#each [["chat_app", "chat", "message"], ["terminal_app", "terminal", "terminal"]] as const as [key, name, badge]}
            {@const on = CHAT_BUILT ? ui[key] : key === "terminal_app"}
            <div class="row lead">
              <span class="appico"><img src={appIcon} alt="" /><i><Icon name={badge} size={9} /></i></span>
              <span class="grow">{t(`set.apps.${name}`)}<small>{!CHAT_BUILT && key === "chat_app" ? t("set.apps.notYet") : t(`set.apps.${name}Sub`)}</small></span>
              <!-- at least one stays on -->
              <input type="checkbox" role="switch" aria-label={t(`set.apps.${name}`)} checked={on}
                disabled={!CHAT_BUILT || (on && !ui[key === "chat_app" ? "terminal_app" : "chat_app"])} onchange={(e) => set(key, e.currentTarget.checked)} />
            </div>
          {/each}
        </section>
        <h4>{t("set.apps.opens")}</h4>
        <section>
          <div class="row">
            <span class="grow">{t("set.apps.notif")}<small>{t("set.apps.notifSub")}</small></span>
            <span class="seg" role="group" aria-label={t("set.apps.notif")}>
              {#each ["last", "chat", "terminal"] as const as v}
                <button class:on={ui.notify_opens === v} disabled={!CHAT_BUILT && v === "chat"} onclick={() => set("notify_opens", v)}>{t(`set.apps.open.${v}`)}</button>
              {/each}
            </span>
          </div>
          <div class="row">
            <span class="grow">{t("set.apps.shell")}<small>{t("set.apps.shellSub")}</small></span>
            <small>{t("set.apps.always")}</small>
          </div>
        </section>
        <p class="note">{t("set.apps.note")}</p>
      {:else if sec === "mobile" || sec === "tailscale"}
        <PhoneSettings {upd} page={sec} onpage={(p) => (sec = p)} ontelegram={() => (sec = "telegram")} machines={hosts.filter((h) => h.state === "ok").map((h) => ({ name: h.name, label: h.label || h.name }))} added={hosts.map((h) => ({ name: h.name, label: h.label || h.name }))} />
      {:else if sec === "host"}
        <!-- FR-114 / SEC-44: SSH hosts and paired devices (mockups 46 + 47) -->
        <h4>
          {t("set.host.title")}<span class="hint">{t("set.host.sub")}</span>
          <button class="mini pri" onclick={onAddHost}>{t("set.host.add")}</button>
        </h4>
        {#if hostErr}<div class="errs" role="alert"><span>{hostErr}</span></div>{/if}
        <section>
          {#each hosts as h (h.name)}
            {@const hu = hostUpd[h.name]}
            {@const sub = [h.label ? h.name : "", hostVer[h.name] ? `gembala ${hostVer[h.name]}` : "", h.bin && h.bin !== "gembala" ? h.bin : ""].filter(Boolean).join(" · ")}
            <div class="row">
              <span>
                <span class="name">{#if hostName?.host === h.name}
                  <!-- svelte-ignore a11y_autofocus -->
                  <input class="hostname" autofocus maxlength="40" bind:value={hostName.to} aria-label={t("set.host.rename")} placeholder={h.name}
                    onkeydown={(e) => { if (e.key === "Enter") saveHostName(); else if (e.key === "Escape") (e.stopPropagation(), (hostName = null)); }} onblur={saveHostName} />
                {:else}{h.label || h.name}{/if} <span class="st {hostStateCls(h.state)}">{t(`set.host.st.${h.state}`)}</span></span>
                {#if sub}<small>{sub}</small>{/if}
                {#if hu}<small>{hu.state === "busy" ? t("set.host.updBusy") : hu.state === "wait" ? t("set.host.updWaiting") : hu.err}</small>{/if}
              </span>
              {#if hostDelAsk === h.name}
                <span class="acts">
                  {t("set.host.removeAsk", { host: h.label || h.name })}
                  <button class="mini" onclick={() => (hostDelAsk = "")}>{t("common.cancel")}</button>
                  <button class="mini danger" onclick={() => ((hostDelAsk = ""), onRemoveHost(h.name))}>{t("set.host.remove")}</button>
                </span>
              {:else}
                <span class="acts">
                  {#if h.state === "login"}<button class="mini pri" onclick={() => onHostLogin(h.name)}>{t("set.host.login")}</button>{/if}
                  {#if hu?.state === "wait"}
                    <button class="mini" onclick={() => onHostWaitEnd(h.name)}>{t("hostm.updCancel")}</button>
                  {:else if hu?.state !== "busy" && h.state === "ok" && hostVer[h.name] && newer(appVer, hostVer[h.name])}
                    <button class="mini" onclick={() => onHostUpdate(h.name)}>{t("set.host.upd")}</button>
                  {/if}
                  {#if h.state === "lost" || h.state === "outdated" || h.state === "login"}
                    <button class="mini" onclick={() => onReconnect(h.name)}>{t("set.host.reconnect")}</button>
                  {/if}
                  <button class="mini" onclick={() => (hostName = { host: h.name, to: h.label || h.name })}>{t("set.host.rename")}</button>
                  <button class="mini danger" onclick={() => (hostDelAsk = h.name)}>{t("set.host.remove")}</button>
                  <input type="checkbox" role="switch" class="hostsw" checked={h.state !== "off"} onchange={(e) => onHostOff(h.name, !e.currentTarget.checked)} aria-label={t("set.host.use", { host: h.label || h.name })} title={t("set.host.useSub")} />
                </span>
              {/if}
            </div>
          {:else}
            <div class="row"><span>{t("set.host.empty")}</span></div>
          {/each}
          {#if hosts.length}
            <div class="row">
              <span class="grow">{t("set.host.start")}<small>{t("set.host.startSub")}</small></span>
              <input type="checkbox" role="switch" checked={hostsStart} onchange={(e) => onHostsStart(e.currentTarget.checked)} aria-label={t("set.host.start")} />
            </div>
          {/if}
        </section>
        {#each hosts.filter((h) => h.state === "ok") as h (h.name)}
          {@const pl = hostPairs[h.name]}
          {@const hs = hostStats[h.name]}
          {@const au = hostAuto[h.name]}
          {#if hostAgents[h.name]}
            <!-- FR-125 (TECH 69.10): nothing is installed by itself; the maker's own command, typed into a pane there -->
            <h4>
              {t("set.host.agents", { host: h.label || h.name })}<span class="hint">{t("set.host.agentsSub")}</span>
              <button class="mini" disabled={agentsBusy === h.name} onclick={() => loadHostAgents(h.name, true)}>{t(agentsBusy === h.name ? "host.connecting" : "set.host.agentsCheck")}</button>
            </h4>
            <section>
              {#each hostAgents[h.name] as a (a.agent)}
                {@const fits = agentFits(a.agent, hs?.disk)}
                <div class="row">
                  <span class="grow">{a.name}<small>{a.installed ? a.version || t("set.host.agentOn") : fits ? t(a.install.startsWith("npm") ? "set.host.agentNode" : "set.host.agentSize", { mb: agentMb(a.agent) }) : t("set.host.agentFull", { mb: agentMb(a.agent) })}</small></span>
                  {#if !a.installed}<button class="mini" disabled={!fits} onclick={() => onHostAgent(h.name, a)}>{t("set.host.agentGo")}</button>{/if}
                </div>
              {/each}
            </section>
          {/if}
          {#if tgHosts[h.name] && consoles[h.name]}
            <!-- FR-125 (TECH 69.5): only a host new enough to know when the user is away -->
            <h4>{t("set.hosttg.title", { host: h.label || h.name })}<span class="hint">{t("set.hosttg.sub")}</span></h4>
            <section><HostTelegram host={h.name} label={h.label || h.name} tg={tgHosts[h.name]} macBot={tg?.name ? tg.bot : ""} /></section>
          {/if}
          {#if hs || au}
            <!-- FR-125: what the machine can carry, and whether its daemon comes back after a restart -->
            <h4>{t("set.host.machine", { host: h.label || h.name })}</h4>
            <section>
              {#if hs}
                {@const ram = ramLine(hs)}
                <div class="row">
                  <span class="grow">{t("set.host.ram")}<small>{t("set.host.ramSub", { n: hs.agents.suggested, max: hs.agents.max })}</small></span>
                  <span class="m nowrap">{t("set.host.ramOf", ram)}{hs.asleep ? ` · ${t("set.host.asleepN", { n: hs.asleep })}` : ""}</span>
                </div>
              {/if}
              {#if hs?.disk}
                <div class="row">
                  <span class="grow">{t("set.host.disk")}<small>{t(hs.disk.available < DISK_LOW ? "err.disk_low" : "set.host.diskSub")}</small></span>
                  <span class="m nowrap">{t("set.host.diskLeft", { left: gb(hs.disk.available), total: gb(hs.disk.total) })}</span>
                </div>
              {/if}
              {#if hs?.idle_sleep !== undefined}
                <div class="row">
                  <span class="grow">{t("set.host.idle")}<small>{t("set.host.idleSub")}</small></span>
                  <select aria-label={t("set.host.idle")} value={hs.idle_sleep} onchange={(e) => setIdle(h.name, +e.currentTarget.value)}>
                    {#each [5, 15, 30, 60] as n}<option value={n}>{t("set.general.mins", { n })}</option>{/each}
                    <option value={0}>{t("set.general.never")}</option>
                  </select>
                </div>
              {/if}
              {#if au}
                <div class="row">
                  <span class="grow">{t("set.host.autostart")}<small>{t(au.systemd ? "set.host.autostartSub" : "set.host.noSystemd", { host: h.label || h.name })}</small></span>
                  <input type="checkbox" role="switch" checked={au.unit} disabled={!au.systemd} onchange={(e) => setAutostart(h.name, e.currentTarget.checked)} aria-label={t("set.host.autostart")} />
                </div>
              {/if}
            </section>
          {/if}
          {@const con = consoles[h.name]}
          {#if con}
            <!-- FR-127: `gembala` typed in an ssh session on the host -->
            <h4>{t("set.host.ssh")}</h4>
            <section>
              <div class="row">
                <span class="grow">{t("set.host.sshOn")}<small>{t("set.host.sshSub", { host: h.name })}</small></span>
                <input type="checkbox" role="switch" checked={con.on} onchange={(e) => (e.currentTarget.checked ? newCode(h.name) : sshAct(h.name, "console.disable"))} aria-label={t("set.host.sshOn")} />
              </div>
              {#if sshCode?.host === h.name}
                <div class="row">
                  <span class="grow"><b class="m sshcode">{sshCode.code}</b><small>{t("set.host.sshOnce")}</small></span>
                  <button class="mini" onclick={() => navigator.clipboard?.writeText(sshCode!.code).then(() => (sshCopied = true)).catch(() => {})}>{t(sshCopied ? "set.host.sshCopied" : "wel.copy")}</button>
                  <button class="mini pri" onclick={() => (sshCode = null)}>{t("set.host.sshSaved")}</button>
                </div>
              {:else if con.on}
                <div class="row">
                  <span class="grow">{t("set.host.sshCode")}<small>{t(con.locked ? "set.host.sshLocked" : sshFp[h.name] && sshFp[h.name] !== con.fp ? "set.host.sshChanged" : "set.host.sshCodeSub")}</small></span>
                  <button class="mini" onclick={() => newCode(h.name)}>{t("host.sshNewCode")}</button>
                </div>
              {/if}
              {#each con.sessions as s (s.id)}
                <div class="row">
                  <span class="grow">{t("set.host.sshSession", { from: s.from || "?" })}<small>{new Date(s.since * 1000).toLocaleTimeString(loc(), { hour: "2-digit", minute: "2-digit" })}{s.pane && meta?.[s.pane]?.name ? ` · ${meta[s.pane].name}` : ""}</small></span>
                  <button class="mini danger" onclick={() => sshAct(h.name, "console.kick", { id: s.id })}>{t("host.sshKick")}</button>
                </div>
              {/each}
            </section>
          {/if}
          <h4>
            {t("set.host.devices", { host: h.label || h.name })}<span class="hint">{t("set.host.devicesSub")}</span>
            {#if pl?.fp}<span class="m hfp">{t("set.host.fp", { fp: shortFp(pl.fp) })}</span>{/if}
          </h4>
          <section>
            {#if !pl}
              <div class="row"><span>{t("common.loading")}</span></div>
            {:else if !pl.active.length && !pl.pending.length}
              <div class="row"><span>{t("set.host.noDevices")}</span></div>
            {:else}
              {#each pl.active as p (p.id)}
                {@const dk = `${h.name}:${p.id}`}
                <div class="row">
                  <span>
                    <span class="name">{p.name || p.id} <span class="st approved">{t("set.host.paired")}</span>{#if p.since}<span class="st">{pairDate(p.since)}</span>{/if}</span>
                    <small><code>{p.id}</code></small>
                  </span>
                  <span class="acts">
                    {#if devDelAsk === dk}
                      <button class="mini" onclick={() => (devDelAsk = "")}>{t("common.cancel")}</button>
                      <button class="mini danger" onclick={() => pairAct(h.name, "pair.remove", p.id)}>{t("set.host.removeDevSure")}</button>
                    {:else}
                      <button class="mini" onclick={() => (devDelAsk = dk)}>{t("set.host.removeDev")}</button>
                    {/if}
                  </span>
                </div>
              {/each}
              {#each pl.pending as p (p.id)}
                <div class="row">
                  <span>
                    <span class="name">{p.name || p.id} <span class="st changed">{t("set.host.pending")}</span>{#if p.since}<span class="st">{pairDate(p.since)}</span>{/if}</span>
                    <small>{t("set.host.pendingSub")}</small>
                  </span>
                  <span class="acts">
                    <button class="mini" onclick={() => pairAct(h.name, "pair.reject", p.id)}>{t("set.host.reject")}</button>
                    <button class="mini pri" onclick={() => pairAct(h.name, "pair.approve", p.id)}>{t("set.host.approve")}</button>
                  </span>
                </div>
              {/each}
            {/if}
          </section>
        {/each}
        <p class="note">{t("set.host.note")}</p>
      {:else if sec === "keamanan" && sub}
        <!-- pen 119: what goes out, and who can come in -->
        <section>
          <div class="row"><span>{t("set.sec.net")}<small>{t("set.sec.netSub")}</small></span><span class="m">{[tg?.state === "on" ? "Telegram" : "", cfg.values.update?.check !== false ? "GitHub" : ""].filter(Boolean).join(" · ") || t("set.sec.off")}</span></div>
          {@render link(t("set.nav.telegram"), t("set.desc.telegram"), () => go("telegram"))}
          {@render link(t("set.nav.host"), t("set.desc.host"), () => go("host"), String(hosts.length || ""))}
          {@render link(t("set.nav.diagnostik"), t("set.desc.diagnostik"), () => go("diagnostik"))}
        </section>
        <h4>{t("set.sec.behind")}<span class="hint">{t("set.sec.behindHint")}</span></h4>
        <section>
          <div class="row"><span>{t("set.sec.stamp")}<small>{t("set.sec.stampSub")}</small></span><span class="m nowrap">[Gembala · from shell-6]</span></div>
          {#if ui.mode !== "simple"}<div class="row"><span>{t("set.sec.door")}<small>{t("set.sec.doorSub")}</small></span><span class="m">$TMPDIR/gembala</span></div>{/if}
          <div class="row"><span>{t("set.sec.buttons")}<small>{t("set.sec.buttonsSub")}</small></span><span class="m">{t("set.sec.locked")}</span></div>
          <div class="row"><span>{t("set.sec.newTerm")}<small>{t("set.sec.newTermSub")}</small></span><span class="m">{t("set.sec.clean")}</span></div>
          <div class="row"><span>{t("set.sec.links")}<small>{t("set.sec.linksSub")}</small></span><span class="m">{t("set.sec.askFirst")}</span></div>
        </section>
      {:else if sec === "keamanan"}
        <!-- Gembala.pen 36: values come from the daemon's rules, not retyped; cross-workspace exception
             belum ada di daemon (msg.rs same_workspace), jadi tombol "+ Pengecualian" tidak dibuat -->
        <h4>{t("set.sec.a2a")}</h4>
        <section>
          <div class="row">
            <span>{t("set.sec.order")}<small>{t("set.sec.orderSub")}</small></span>
            <span class="state">{t("set.sec.orderState")}</span>
          </div>
          <div class="row">
            <span>{t("set.sec.peek")}<small>{t("set.sec.peekSub")}</small></span>
            <span class="state">{t("set.sec.peekState")}</span>
          </div>
          {#if ui.mode !== "simple"}<div class="row">
            <span>{t("set.sec.brake")}<small>{t("set.sec.brakeSub", { rate: rate ?? "—", hops: hops ?? "—" })}</small></span>
            <span class="state">{t("set.sec.brakeState")}</span>
          </div>{/if}
          <div class="row">
            <span>{t("set.sec.panic")}<small>{t("set.sec.panicSub")}</small></span>
            <span class="caps">{@render caps(stopKey)}</span>
          </div>
        </section>
        <h4>{t("set.sec.log")}<span class="hint">{t("set.sec.logHint")}</span></h4>
        <section>
          {#if ui.mode !== "simple"}<div class="row">
            <span>{t("set.sec.logAt")}<small>{t("set.sec.logAtSub")}</small></span>
            <span class="m">{auditDir}</span>
          </div>{/if}
          <div class="row">
            <span>{t("set.sec.logAge")}<small>{t("set.sec.logAgeSub")}</small></span>
            <span class="m">{t("set.sec.days", { n: 14 })}</span>
          </div>
          <div class="row">
            <span>{t("set.sec.logOpen")}</span>
            <button class="mini" onclick={() => reveal("audit")}>{t("common.open")}</button>
          </div>
        </section>
        {@render more("set.moreIs.keamanan")}
      {:else if sec === "diagnostik" && sub}
        <!-- FR-119 pen 179: Diagnostik › Lanjutan, how Gembala was installed, the local network check, and where its files are -->
        <h4>{t("set.diag.verH")}</h4>
        <section>
          <div class="row"><span>{t("set.upd.via")}</span><span class="m">{upd?.brew ? "Homebrew" : t("set.upd.source")}</span></div>
          <div class="row">
            <span>{t("set.diag.releasePage")}<small>{t("set.diag.releasePageSub")}</small></span>
            <button class="mini" aria-label={t("set.diag.releasePage")} onclick={() => invoke("open_url", { url: "https://github.com/AHanif52/gembala/releases" })}>{t("common.open")}</button>
          </div>
          {#if daemon?.polkit !== undefined}
            <div class="row">
              <span>{t("set.diag.polkit")}<small>{daemon.polkit ? t("set.diag.polkitOn") : t("set.diag.polkitOff")}</small></span>
              <span class="m">{daemon.polkit ? "polkit" : "—"}</span>
            </div>
          {/if}
        </section>
        <h4>{t("set.diag.lan")}</h4>
        <section>
          <div class="row col">
            <span>{t("set.diag.lanSub")}</span>
            <div class="envrow">
              <input class="tin mono" bind:value={lan.addr} placeholder="192.168.1.10:5432" spellcheck="false" aria-label={t("set.diag.lan")}
                onkeydown={(e) => e.key === "Enter" && lanCheck()} />
              <button class="mini fit" disabled={lan.busy} onclick={lanCheck}>{t("set.diag.lanBtn")}</button>
            </div>
            {#if lan.out}<small role="status">{lan.out}</small>{/if}
          </div>
        </section>
        <h4>{t("set.diag.fileH")}</h4>
        <section>
          <div class="row"><span>{t("set.diag.sock")}<small>{t("set.diag.sockSub")}</small></span><span class="m">$TMPDIR/gembala</span></div>
          <div class="row"><span>{t("set.diag.cfgFile")}</span><span class="m" aria-label={t("set.diag.cfgFile")}>{cfg.path}</span></div>
          <div class="row"><span>{t("set.diag.cfgState")}</span><span class="m">{cfg.errors.length ? tn("set.diag.problems", cfg.errors.length) : t("set.sec.clean")}</span></div>
        </section>
      {:else}
        <!-- FR-119 pen 121: one health card from what the app knows (versions, protocol, config); nothing is guessed -->
        {@const same = !!daemon?.daemon && daemon.daemon === version}
        {@const okAll = same && daemon?.proto != null && !cfg.errors.length}
        <section class="health" class:warn={!okAll}>
          <span class="hsum"><Icon name={okAll ? "check" : "pulse"} size={16} /><b>{okAll ? t("set.diag.allOk") : t("set.diag.notOk")}</b></span>
          <ul>
            <li class:no={!same}><span>{same ? t("set.diag.vSame") : t("set.diag.vDiff")}</span><span class="m">{daemon?.daemon ?? t("set.diag.unknown")}</span></li>
            <li class:no={daemon?.proto == null}><span>{t("set.diag.proto")}</span><span class="m">{daemon?.proto ?? t("set.diag.unknown")}</span></li>
            <li class:no={!!cfg.errors.length}><span>{cfg.errors.length ? tn("set.diag.problems", cfg.errors.length) : t("set.diag.cfgOk")}</span><span class="m">config.toml</span></li>
          </ul>
        </section>
        <h4>{t("set.diag.verH")}</h4>
        <section>
          <div class="row">
            <span>Gembala {version}<small>{updLine}</small></span>
            <span class="acts">
              <button class="mini" onclick={onwhatsnew}>{t("set.diag.whatsNew")}</button>
              <button class="mini" onclick={() => call("update.check").catch(() => {})}>{t("set.upd.check")}</button>
            </span>
          </div>
          <div class="row"><span>{t("set.upd.auto")}<small>{t("set.upd.autoSub")}</small></span><input type="checkbox" role="switch" aria-label={t("set.upd.auto")} checked={cfg.values.update?.check !== false} onchange={(e) => set("check" as keyof Ui, e.currentTarget.checked as never, "update")} /></div>
        </section>
        <h4>{t("set.diag.agents")}</h4>
        <section>
          {#each Object.values(meta) as m}
            <div class="row">
              <span>{m.name || m.profile}<small>{m.agent === "agy" ? t("set.diag.byStatusline") : ["claude", "codex", "opencode", "omp", "commandcode"].includes(m.agent) ? t("set.diag.byHook") : m.agent === "custom" || m.agent === "gemini" ? t("set.diag.byScreen") : t("set.diag.byShell")}</small></span>
              <span class="m">{m.status ? tOr(`status.${m.status}`, m.status) : "-"}</span>
            </div>
          {:else}
            <div class="row"><span>{t("msg.noPanes")}</span></div>
          {/each}
        </section>
        <h4>{t("set.diag.help")}<button class="lnk" onclick={() => go("diagnostik", "more")}>{t("set.more")}<Icon name="right" size={12} /></button></h4>
        <section>
          <div class="row">
            <span>{t("set.diag.bug")}<small>{t("rep.settingSub")}</small></span>
            <button class="mini" onclick={onreport}>{t("rep.title")}…</button>
          </div>
          <div class="row">
            <span>{t("set.diag.ownFiles")}</span>
            <button class="mini" onclick={() => invoke("md_file_action", { action: "text", path: cfg.path }).catch((e) => (failed = String(e)))}>config.toml</button>
          </div>
          {#if resetAsk}
            <div class="row" role="alert">
              <span>{t("set.diag.resetAsk")}</span>
              <span><button class="mini" onclick={() => (resetAsk = false)}>{t("common.cancel")}</button> <button class="mini" onclick={reset}>{t("common.delete")}</button></span>
            </div>
          {:else}
            <div class="row">
              <span>{t("set.diag.reset")}<small>{t("set.diag.resetSub")}</small></span>
              <button class="mini danger" aria-label={t("set.diag.reset")} onclick={() => (resetAsk = true)}>Reset…</button>
            </div>
          {/if}
        </section>
      {/if}
    </div>
  </div>
  {#if ai}
    {@const who = agentProfiles.find((p) => p.id === ai?.profile)?.name.split(",")[0] ?? ""}
    <!-- pen 180: Atur pakai AI over Settings; the agent works in a visible tab and only writes a draft -->
    <div class="aiveil" role="presentation">
      <div class="aidlg" role="dialog" aria-label={t("hn.set.aiTitle")}>
        <div class="aihead"><span class="grow"><b>{t("hn.set.aiTitle")}</b><small>{t("hn.set.aiSub", { who })}</small></span>
          <button class="aix" aria-label={t("common.close")} onclick={() => (ai = null)}>×</button></div>
        <b>{t("hn.set.what")}</b>
        <div class="airow">
          <span class="seg">{#each [["recipe", "hn.set.whatRecipe"], ["config", "hn.set.whatCfg"], ["agent", "hn.set.whatAgent"]] as [k, l]}
            <button class:on={ai.target === k} onclick={() => ai && (ai.target = k as AiAsk["target"])}>{t(l as "hn.set.whatRecipe")}</button>{/each}</span>
          <span class="grow"></span>
          {#if ai.target === "recipe"}
            <select aria-label={t("hn.set.which")} bind:value={ai.id}>
              <option value="">{t("hn.set.newRecipe")}</option>
              {#each recipes as r (r.id)}<option value={r.id}>{r.recipe?.name || r.id}</option>{/each}
            </select>
          {:else if ai.target === "config"}
            <select aria-label={t("hn.set.cfgPart")} title={t("hn.set.cfgPartSub")} bind:value={ai.section}>
              <option value="">{t("hn.set.cfgAny")}</option>
              {#each SECTIONS.filter((k) => !["harness", "keamanan", "proses", "diagnostik"].includes(k)) as k}<option value={k}>{t(`set.nav.${k}`)}</option>{/each}
            </select>
          {:else}
            <select aria-label={t("hn.set.file")} title={t("hn.set.fileSub")} bind:value={ai.file}><option>AGENTS.md</option><option>CLAUDE.md</option><option>GEMINI.md</option></select>
          {/if}
        </div>
        {#if ai.target === "recipe" && !ai.id}<input class="tin" bind:value={ai.fresh} placeholder={t("hn.set.newName")} aria-label={t("hn.set.newName")} />{/if}
        <b>{t("hn.set.need")}</b>
        <!-- svelte-ignore a11y_autofocus -->
        <textarea class="tin aiask" rows="5" bind:value={ai.ask} placeholder={t("hn.set.needPh")} aria-label={t("hn.set.need")} autofocus></textarea>
        <b>{t("hn.set.with")}</b>
        <div class="airow">
          <select aria-label={t("hn.set.with")} bind:value={ai.profile} onchange={() => ai && (ai.model = "")}>
            {#each agentProfiles as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
          </select>
          {#if aiModels.length}<select aria-label={t("hn.set.model")} bind:value={ai.model}><option value="">{t("hn.set.modelDefault")}</option>
            {#each aiModels as m (m.id)}<option value={m.id}>{m.label}</option>{/each}</select>{/if}
        </div>
        <small class="ainote"><span aria-hidden="true">ⓘ</span> {ai.target === "agent" ? t("hn.set.aiNoteAgent") : ai.target === "config" ? t("hn.set.aiNoteCfg", { who }) : t("hn.set.aiNote", { who })}</small>
        <div class="aiacts">
          <button class="mini" onclick={() => (ai = null)}>{t("common.cancel")}</button>
          <button class="mini pri" disabled={!aiReady} onclick={startAi}>✦ {t("hn.set.go")}</button>
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .veil {
    position: fixed;
    inset: 0;
    z-index: 10;
    display: grid;
    place-items: center;
    background: rgba(0, 0, 0, 0.5); /* the terminal behind really recedes */
  }
  /* FR-55: toolbar editor (pen 64): what it looks like, then one box per side */
  .tbshow {
    border: 1px solid var(--edge);
    border-radius: 10px;
    background: var(--bg);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .tbshow > span {
    display: block;
    padding: 12px 14px 26px;
    color: var(--tx-claude);
  }
  .tbshow > div {
    display: flex;
    gap: 14px;
    padding: 9px 14px;
    overflow: hidden;
    border-top: 1px solid var(--edge);
    color: var(--muted);
    white-space: nowrap;
  }
  .tbshow b {
    color: var(--fg);
    font-weight: 600;
  }
  .tbshow i {
    flex: 1;
  }
  .tbzone {
    display: flex;
    flex-wrap: wrap;
    align-content: flex-start;
    gap: 8px;
    min-height: 32px;
    padding: 9px;
    border: 1px solid var(--edge);
    border-radius: 10px;
    background: var(--sec);
  }
  .tbchip {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 32px;
    box-sizing: border-box;
    padding: 0 8px 0 12px;
    border: 1px solid var(--edge);
    border-radius: 8px;
    background: var(--ctl);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
    cursor: grab;
    user-select: none;
  }
  .tbchip.lift {
    opacity: 0.4;
  }
  .tbx {
    padding: 0 2px;
    border: 0;
    background: none;
    color: var(--muted);
    font: 14px system-ui, -apple-system, sans-serif;
    cursor: pointer;
  }
  .tbx:hover {
    color: var(--tx-red);
  }
  /* FR-39 (pen 63): shortcuts in two columns; the key caps are the button that changes them */
  .kcols {
    columns: 2;
    column-gap: 16px;
  }
  .kcols > div {
    break-inside: avoid;
    padding-bottom: 18px;
  }
  .kcols h4 {
    margin-top: 0;
  }
  .krow {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 34px;
    padding: 0 12px;
  }
  .krow + .krow {
    border-top: 1px solid var(--edge);
  }
  .klabel {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .krow .keyin {
    width: 150px;
  }
  .caps {
    display: flex;
    flex: none;
    align-items: center;
    gap: 4px;
    padding: 0;
    border: 0;
    background: none;
  }
  .caps kbd {
    display: grid;
    place-items: center;
    box-sizing: border-box;
    min-width: 22px;
    height: 20px;
    padding: 0 5px;
    border: 1px solid var(--edge);
    border-radius: 5px;
    background: var(--ctl);
    color: var(--fg);
    font: 11px system-ui, -apple-system, sans-serif;
  }
  button.caps:hover kbd {
    border-color: var(--muted);
  }
  .caps.custom kbd {
    border-color: var(--accent);
  }
  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font: 12px system-ui, -apple-system, sans-serif;
    cursor: pointer;
  }
  .link:hover {
    color: var(--fg);
    text-decoration: underline;
  }
  /* pen 180: Atur pakai AI sits over Settings, same surface tokens */
  .aiveil {
    position: fixed;
    inset: 0;
    z-index: 11;
    display: grid;
    place-items: center;
    background: rgba(0, 0, 0, 0.35);
  }
  .aidlg {
    display: flex;
    flex-direction: column;
    gap: 10px;
    box-sizing: border-box;
    width: min(660px, calc(100vw - 48px));
    padding: 20px 24px;
    border: 1px solid color-mix(in srgb, var(--fg) 13%, var(--card));
    border-radius: 14px;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .aihead {
    display: flex;
    align-items: flex-start;
    margin-bottom: 6px;
  }
  .aihead .grow {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .aihead b {
    font-size: 18px;
  }
  .aihead small,
  .ainote {
    color: var(--muted);
    font-size: 12.5px;
  }
  .aix {
    width: 28px;
    height: 28px;
    border: 1px solid color-mix(in srgb, var(--fg) 13%, var(--card));
    border-radius: 8px;
    background: var(--bg);
    color: var(--muted);
    font-size: 16px;
  }
  .aidlg > b {
    margin-top: 8px;
  }
  .airow {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .aiask {
    min-height: 110px;
    resize: vertical;
  }
  .ainote {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 6px;
  }
  .aiacts {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 6px;
  }
  .modal {
    /* FR-119 (pen 60): card surfaces and controls one step up from the dialog, in both themes */
    --sec: color-mix(in srgb, var(--fg) 3.5%, var(--card));
    --ctl: color-mix(in srgb, var(--fg) 9%, var(--card));
    --edge: color-mix(in srgb, var(--fg) 13%, var(--card));
    display: grid;
    grid-template-columns: 204px 1fr;
    grid-template-rows: 1fr;
    box-sizing: border-box;
    width: min(920px, calc(100vw - 32px));
    height: min(760px, calc(100vh - 48px));
    border: 1px solid var(--edge);
    border-radius: 14px;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
    overflow: hidden;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    overflow-y: auto;
    padding: 16px 10px;
    background: color-mix(in srgb, var(--bg) 30%, var(--side));
  }
  .find {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 10px;
    border: 1px solid var(--edge);
    border-radius: 8px;
    background: var(--sec);
    color: var(--muted);
  }
  .find:focus-within {
    border-color: var(--accent);
  }
  .find input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: 0;
    background: none;
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .gname {
    padding: 14px 10px 4px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
  }
  nav button {
    display: flex;
    flex: none;
    align-items: center;
    gap: 10px;
    min-height: 32px;
    padding: 0 10px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--muted);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  nav button:hover {
    color: var(--fg);
  }
  nav button.on {
    background: color-mix(in srgb, var(--fg) 12%, var(--side));
    color: var(--fg);
    font-weight: 600;
  }
  nav .hit {
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
    padding: 6px 10px;
    color: var(--fg);
  }
  nav .hit:first-of-type {
    margin-top: 10px;
  }
  nav .hit:hover {
    background: var(--ctl);
  }
  nav .none {
    padding: 12px 10px;
  }
  .body {
    overflow: auto;
    padding: 0 26px 26px;
  }
  header {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: flex-start;
    gap: 12px;
    margin: 0 -26px 16px;
    padding: 20px 26px 4px;
    background: var(--card);
  }
  .ttl {
    flex: 1;
    min-width: 0;
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    font: 600 19px/1.3 system-ui, -apple-system, sans-serif;
  }
  .ttl p {
    margin: 3px 0 0;
    color: var(--muted);
  }
  .crumb {
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    font-weight: 500;
    cursor: pointer;
  }
  .crumb:hover {
    color: var(--fg);
  }
  .sq {
    display: grid;
    flex: none;
    place-items: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: 7px;
    background: var(--ctl);
    color: var(--muted);
    cursor: pointer;
  }
  .sq:hover {
    color: var(--fg);
  }
  section {
    border: 1px solid var(--edge);
    border-radius: 10px;
    background: var(--sec);
    overflow: hidden;
  }
  section + section,
  .more {
    margin-top: 20px;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 11px 14px;
  }
  .row + .row {
    border-top: 1px solid var(--edge);
  }
  .row.lead {
    gap: 14px;
  }
  .row.lead .grow {
    flex: 1;
    min-width: 0;
  }
  .row.lead .grow small {
    display: block;
    margin-top: 2px;
    color: var(--muted);
    font-size: 12px;
  }
  section:not(:has(*)) {
    display: none;
  }
  button.to {
    box-sizing: border-box;
    width: 100%;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  button.to:hover {
    background: var(--ctl);
  }
  button.to .grow {
    flex: 1;
  }
  button.to > :global(svg) {
    color: var(--muted);
  }
  .foot,
  .profs {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    margin-top: 14px;
  }
  .profs {
    margin: 0 0 18px;
  }
  .profs .acts,
  .foot .acts {
    margin-left: auto;
  }
  .foot .mini {
    white-space: nowrap;
  }
  /* pen 62: theme cards, drawn in their own colors whatever theme is on */
  .themes {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 12px;
  }
  .themes button {
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font: 12px system-ui, -apple-system, sans-serif;
    text-align: left;
    cursor: pointer;
  }
  .themes button.on {
    color: var(--fg);
    font-weight: 600;
  }
  .shot {
    display: flex;
    height: 60px;
    margin-bottom: 8px;
    overflow: hidden;
    border: 1px solid var(--edge);
    border-radius: 10px;
  }
  .themes .on .shot {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .shot > span {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 6px;
    box-sizing: border-box;
    padding: 10px 12px 10px 14%;
    background: linear-gradient(90deg, #111111 24%, #000000 24%);
  }
  .shot > span:only-child {
    padding-left: 22%;
  }
  .shot > .light {
    background: linear-gradient(90deg, #dad8d4 24%, #e6e4e1 24%);
  }
  .shot i {
    margin-left: 14%;
    width: 80%;
    height: 4px;
    border-radius: 2px;
    background: #8b8b8b;
  }
  .shot i:nth-child(1) {
    background: #e5e5e5;
  }
  .shot .light i:nth-child(1) {
    background: #38373b;
  }
  .shot i:nth-child(2) {
    width: 55%;
  }
  /* pen 69 */
  .sumup {
    padding: 14px 16px;
    overflow: visible; /* the balloon under the bar may hang past the card */
  }
  .sumup > div:first-child {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .sumup b {
    font-size: 22px;
    font-weight: 600;
  }
  .sumup small + b {
    margin-left: 18px;
  }
  .stack {
    display: flex;
    gap: 3px;
    margin: 12px 0;
  }
  .stack .seg {
    flex: 1 1 0;
    min-width: 3px;
    height: 9px;
    padding: 0;
    border: 0;
    border-radius: 3px;
    cursor: pointer;
  }
  .stack .seg,
  .keyline button {
    transition: opacity 0.12s;
  }
  .dimmed {
    opacity: 0.35;
  }
  .ofmac {
    margin-left: auto;
    color: var(--muted);
    font-size: 12px;
  }
  .stack {
    position: relative;
  }
  .ptip {
    position: absolute;
    top: 17px;
    z-index: 2;
    display: grid;
    gap: 4px;
    width: 236px;
    padding: 9px 11px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--card);
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.28);
    font-size: 12px;
    pointer-events: none;
  }
  .ptip b {
    font-size: 13px;
  }
  .ptip b small {
    margin-left: 7px;
    color: var(--muted);
    font-weight: 400;
  }
  .ptip span {
    display: flex;
    justify-content: space-between;
    color: var(--muted);
  }
  .ptip span i {
    color: var(--fg);
    font-style: normal;
  }
  .ptip > small {
    color: var(--muted);
  }
  .m.cols {
    display: flex;
  }
  .m.cols i {
    width: 76px;
    text-align: right;
    font-style: normal;
  }
  h4.colhead .cols {
    margin-left: auto;
    padding-right: 14px;
    font-weight: 400;
    font-size: 12px;
    color: var(--muted);
  }
  button.grp[aria-expanded="true"] {
    background: color-mix(in srgb, var(--tx-green) 8%, transparent);
  }
  .keyline {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 18px;
    color: var(--muted);
    font-size: 12px;
  }
  .keyline button {
    display: grid;
    grid-template-columns: auto auto;
    justify-content: start;
    align-items: center;
    gap: 1px 7px;
    text-align: left;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .keyline button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 3px;
    border-radius: 3px;
  }
  .keyline small {
    grid-column: 2;
    font-size: inherit;
    color: var(--fg);
  }
  .keyline i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
  }
  button.grp {
    width: 100%;
    font: inherit;
    color: inherit;
    text-align: left;
    background: none;
    border: 0;
    cursor: pointer;
  }
  .row.sub {
    min-height: 32px;
    padding-left: 30px;
  }
  /* FR-87: the three "needs you" kinds sit under their parent switch; parent off = they dim */
  .row.off {
    opacity: 0.5;
  }
  /* FR-61 (8): account page, three groups */
  .accd {
    display: flex;
    flex-direction: column;
    padding-bottom: 6px;
    border-top: 1px solid var(--line);
  }
  .accd .grp {
    padding: 10px 12px 2px 30px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  .accd .grp small {
    margin-left: 6px;
    font-weight: 400;
    letter-spacing: 0;
    text-transform: none;
  }
  .row > span:first-child:not(.acts) {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  small,
  .note,
  code {
    color: var(--muted);
    font-size: 12px;
  }
  small {
    line-height: 1.35;
  }
  .m,
  kbd {
    font: 12px "SF Mono", Menlo, monospace;
    color: var(--muted);
    overflow-wrap: anywhere;
    text-align: right;
  }
  .m.nowrap {
    overflow-wrap: normal;
    white-space: nowrap;
  }
  select,
  .mini {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
    box-sizing: border-box;
    height: 30px;
    padding: 0 12px;
    border: 1px solid var(--edge);
    border-radius: 8px;
    background: var(--ctl);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
    cursor: pointer;
  }
  .mini.fit {
    justify-self: start;
  }
  .mini:hover:not(:disabled) {
    border-color: var(--muted);
  }
  select {
    max-width: 240px;
    padding-right: 28px;
    appearance: none;
    -webkit-appearance: none;
    background: linear-gradient(45deg, transparent 50%, var(--muted) 50%) right 14px center / 5px 5px no-repeat, linear-gradient(-45deg, transparent 50%, var(--muted) 50%) right 10px center / 5px 5px no-repeat, var(--ctl);
  }
  /* Gembala.pen 28: macOS-style switch; the knob is drawn as a background so it stays one element
     (pseudo-element tidak dirender di input) */
  input[role="switch"] {
    flex: none;
    width: 34px;
    height: 20px;
    margin: 0;
    border: 0;
    border-radius: 999px;
    background-color: color-mix(in srgb, var(--fg) 24%, var(--card));
    background-image: radial-gradient(circle 8px, #ffffff 97%, transparent 100%);
    background-repeat: no-repeat;
    background-position: 2px center;
    background-size: 16px 16px;
    appearance: none;
    -webkit-appearance: none;
    cursor: pointer;
  }
  input[role="switch"]:checked {
    background-color: var(--accent);
    background-position: right 2px center;
  }
  input[role="switch"]:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .seg {
    display: flex;
    flex: none;
    gap: 2px;
    padding: 1px;
    border: 1px solid var(--edge);
    border-radius: 8px;
    background: var(--ctl);
  }
  .seg button {
    height: 26px;
    padding: 0 10px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font: 12px system-ui, -apple-system, sans-serif;
    white-space: nowrap;
    cursor: pointer;
  }
  .seg button.on {
    background: var(--fg);
    color: var(--card);
    font-weight: 600;
  }
  .keyin {
    width: 150px;
    padding: 3px 6px;
    border: 1px solid var(--accent);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    font: 12px "SF Mono", Menlo, monospace;
  }
  .grow {
    min-width: 0;
  }
  .acts {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }
  .form {
    display: grid;
    gap: 8px;
    padding: 10px 12px;
    border-top: 1px solid var(--line);
    background: var(--bg);
  }
  .form label {
    display: grid;
    gap: 4px;
    font-size: 12px;
    color: var(--muted);
  }
  .form .lbl {
    font-size: 12px;
    color: var(--muted);
  }
  .form .lbl small,
  .form label small {
    display: block;
  }
  .err {
    color: var(--tx-red);
  }
  .form label.inline {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .form input:not([type]) {
    padding: 5px 8px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--card);
    color: var(--fg);
    font: 12px "SF Mono", Menlo, monospace;
  }
  /* Gembala.pen 28/30: bold group title above the card, gray note continuing to its right,
     aksi grup (+ Profil, Periksa ulang) menempel di ujung kanan */
  .appico {
    position: relative;
    flex: none;
    width: 32px;
    height: 32px;
  }
  .appico img {
    width: 32px;
    height: 32px;
    border-radius: 8px;
  }
  .appico i {
    position: absolute;
    right: -3px;
    bottom: -3px;
    display: grid;
    place-items: center;
    width: 14px;
    height: 14px;
    border-radius: 4px;
    background: var(--accent);
    color: #fff;
  }
  h4 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 20px 0 8px;
    font: 600 13px system-ui, -apple-system, sans-serif;
    color: var(--fg);
  }
  header + h4,
  .profs + h4 {
    margin-top: 0;
  }
  h4 > .mini {
    margin-left: auto;
    color: var(--fg);
    font-weight: 400;
  }
  .health {
    display: flex;
    align-items: center;
    gap: 24px;
    padding: 14px 16px;
  }
  .health .hsum {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    color: var(--tx-green);
  }
  .health.warn .hsum {
    color: var(--tx-amber);
  }
  .health .hsum b {
    color: var(--fg);
    font-size: 15px;
  }
  .health ul {
    display: flex;
    flex: 1.4;
    flex-direction: column;
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: 12.5px;
  }
  .health li {
    display: flex;
    justify-content: space-between;
    gap: 12px;
  }
  .health li::before {
    content: "✓";
    color: var(--tx-green);
  }
  .health li.no::before {
    content: "!";
    color: var(--tx-amber);
  }
  .health li > span:first-child {
    flex: 1;
  }
  h4 > .lnk {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    margin-left: auto;
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: 400 12.5px system-ui, -apple-system, sans-serif;
    cursor: pointer;
  }
  h4 > .mini + .mini {
    margin-left: 0;
  }
  h4 > .hint {
    color: var(--muted);
    font-size: 12px;
    font-weight: 400;
  }
  .hostsw {
    align-self: center;
    margin-left: 6px;
  }
  .hostname {
    width: 180px;
    padding: 2px 6px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
  }
  .m.sshcode {
    display: block;
    margin: 0;
    text-align: left;
    user-select: text;
    font-size: 14px;
  }
  h4 > .hfp {
    margin-left: auto;
    font-weight: 400;
  }
  /* agent state (✓ installed / ! not tried yet) and account (used) */
  .state {
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }
  .state.warn {
    color: var(--tx-amber);
  }
  .name {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .badge {
    padding: 0 5px;
    border: 1px solid var(--line);
    border-radius: 4px;
    color: var(--muted);
    font-size: 10px;
    line-height: 15px;
  }
  /* FR-77 review (pen 21) and recipe rows (pen 35) */
  .rdiff {
    max-height: 320px;
    margin: 0 0 10px;
    padding: 8px 10px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    font: 12px "SF Mono", Menlo, monospace;
    white-space: pre-wrap;
  }
  .rdiff .add,
  .ok {
    color: var(--tx-green);
  }
  .rdiff .del,
  .bad {
    color: var(--tx-red);
  }
  .st {
    margin-left: 6px;
    font-size: 11px;
    color: var(--muted);
  }
  .st.approved {
    color: var(--tx-green);
  }
  .st.changed,
  .st.needs_approval {
    color: var(--tx-amber);
  }
  .st.broken {
    color: var(--tx-red);
  }
  .mini:disabled {
    opacity: 0.45;
  }
  .seg button:disabled {
    opacity: 0.45;
  }
  .chain {
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }
  .row.col {
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
    padding-top: 10px;
    padding-bottom: 10px;
  }
  .tin {
    box-sizing: border-box;
    min-width: 0;
    width: 280px;
    min-height: 30px;
    padding: 5px 10px;
    border: 1px solid var(--edge);
    border-radius: 8px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
  }
  .tin.mono {
    font: 12px "SF Mono", Menlo, monospace;
  }
  .row.col .tin {
    width: 100%;
    resize: vertical;
  }
  .envrow {
    display: grid;
    grid-template-columns: 1fr 1fr auto;
    gap: 6px;
    align-items: center;
  }
  .addrow {
    align-self: flex-start;
  }
  /* FR-119 Saran: solid blue main button, radius 8 (same as +page.svelte and the recipe builder) */
  .mini.pri {
    border-color: var(--pri-line);
    border-radius: 8px;
    background: var(--pri-line);
    color: #fff;
    font-weight: 600;
  }
  .errs {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-bottom: 12px;
    padding: 10px 12px;
    border: 1px solid var(--tx-amber);
    border-radius: 6px;
    font: 12px "SF Mono", Menlo, monospace;
  }
  .errs b {
    font: 600 13px system-ui, -apple-system, sans-serif;
  }
  /* FR-80: token field / pairing code with buttons at their own width; unpair; workspace toggles that wrap */
  .tgrow {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .tgrow .tin {
    flex: 1;
  }
  .tgrow .mini,
  .row > .mini {
    white-space: nowrap;
  }
  .tgcode {
    margin-right: auto;
    font-size: 13px;
  }
  .mini.danger {
    border-color: color-mix(in srgb, var(--tx-red) 45%, var(--card));
    color: var(--tx-red);
  }
  /* many workspaces (real app: 7+): toggles go under the label and wrap instead of pushing the modal sideways */
  .tgws {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .tgws .mini.on {
    border-color: var(--accent);
    color: var(--tx-blue);
  }
  /* Gembala.pen 32: trusted-folder note at the end of the add-on page; switch label inside the MCP editor */
  .empty {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0 0 10px;
    padding: 10px 12px;
    border: 1px dashed var(--line);
    border-radius: 6px;
    font-size: 12px;
  }
  .empty span {
    color: var(--muted);
  }
  .warnbox.awake {
    margin: 0 0 8px;
  }
  .warnbox.awake.held {
    border-color: color-mix(in srgb, var(--tx-green) 45%, var(--line));
    background: color-mix(in srgb, var(--tx-green) 9%, transparent);
    color: var(--fg);
  }
  .warnbox {
    margin: 18px 0 0;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    color: var(--muted);
    font-size: 12px;
  }
  .row.col label.inline {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
  }
  .rask {
    margin: 0 0 10px;
    padding: 10px 14px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--bg);
  }
  .rview {
    align-self: flex-end;
    margin-bottom: 8px;
  }
</style>
