<script lang="ts">
  // Fase 1: workspace → tab → pohon split pane (FR-1, 37, 38, 43–46, 50, 52). Tata letak disimpan daemon (FR-45).
  import { onMount, tick, untrack } from "svelte";
  import Tile from "$lib/Tile.svelte";
  import AgentBox from "$lib/AgentBox.svelte";
  import StructuredPane, { forget as forgetCc } from "$lib/StructuredPane.svelte";
  import { agentOpen } from "$lib/commandcode";
  import Settings from "$lib/Settings.svelte";
  import HostDialog from "$lib/HostDialog.svelte";
import changelog from "../../../CHANGELOG.md?raw";
import { inline, sections, upgradeNotes, type ReleaseNotes } from "$lib/whatsnew";
  import Sidebar from "$lib/Sidebar.svelte";
  import { AGENTS, GLYPH, belowOf, muteEnd, muted, shown, sideOf, type SideShow, type SideSize, type Tab, type Ws } from "$lib/sidebar";
  import { loadOf, portText, sum, type Load, type Port, type Stats, type Use } from "$lib/load";
  import LoadCard from "$lib/LoadCard.svelte";
  import WtFiles from "$lib/WtFiles.svelte";
  import WtSetup from "$lib/WtSetup.svelte";
  import { planOf, runOf, type WtPlan, type WtRun } from "$lib/worktree";
  import PortList from "$lib/PortList.svelte";
  import ReviewPage from "$lib/ReviewPage.svelte";
  import { split as splitReview, type Item as ReviewItem, type Note as ReviewNote } from "$lib/review";
  import SharedFiles from "$lib/SharedFiles.svelte";
  import { byPane, spans, type Shared } from "$lib/shared";
  import SideRail from "$lib/SideRail.svelte";
  import Icon, { type IconName } from "$lib/Icon.svelte";
  import Changes from "$lib/Changes.svelte";
  import MdPanel from "$lib/MdPanel.svelte";
  import FolderPanel from "$lib/FolderPanel.svelte";
  import { canSwitch, fileKind } from "$lib/md";
  import { placeMd } from "$lib/finder";
  import OutputView from "$lib/OutputView.svelte";
  import Messages from "$lib/Messages.svelte";
  import Tasks from "$lib/Tasks.svelte";
  import { openCount, type Task } from "$lib/tasks";
  import NewTask from "$lib/NewTask.svelte";
  import Report from "$lib/Report.svelte";
  import HarnessFlow from "$lib/HarnessFlow.svelte";
  import RecipeBuilder from "$lib/RecipeBuilder.svelte";
  import { openRecipe, patchRecipe, type RTab } from "$lib/recipe-builder";
  import { live as runLive, stagePanes, type AiAsk, type AiDraft, type Snap } from "$lib/harness";
  import ContextMenu, { type MenuAt, type MItem } from "$lib/ContextMenu.svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { getVersion } from "@tauri-apps/api/app";
  import { activeAddons, pretty, UI_DEFAULT, type Agent, type Config, type Profile } from "$lib/config";
  import { combo, isMac, keyText, loadCombos, mod } from "$lib/keys.svelte";
  import { homeDir } from "@tauri-apps/api/path";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { call, b64 } from "$lib/daemon";
  import {
    columns, cramped, dividers, neighbor, nudge, panes, place, rects, remove, replace, setRatio, split, swap, valid,
    type Arrow, type Dir, type Divider, type Node,
  } from "$lib/layout";
  import { safeResume, suggestion } from "$lib/resume";
  import { newer, noteLines, upgradeCmd, type Upd } from "$lib/update";
  import { cleanTitle, mentionLabel } from "$lib/label";
  import { KINDS, actKey, blockedKind, clear, enabled, newState, plan, settle, soundOn, where as whereOf, wordKey, type Event as NoticeEvent, type NoticeKind } from "$lib/notice";
  import { frontCard, needPanes, needRows, type GateNeed, type HeldNeed, type MsgNeed, type NeedRow, type OpenNeed, type PaneNeed, type ReplyNeed, type StuckNeed } from "$lib/attention";
  import type { UsageRow } from "$lib/usage";
  import { cleanGrid, crossLink, GRID_MAX, type GridLine, gridInsert, gridLines, gridMove, gridRatio, gridRects, ownerDot, relRows, splitRows, subtabRows, type HelperDot } from "$lib/subtabs";
  import { resolveLang, waitingReasonKey } from "$lib/i18n";
  import { errText, i18n, loc, t as tt, tn as ttn, tOr } from "$lib/i18n/state.svelte";
  import type { Key } from "$lib/i18n";
  import { QUIT_LOCAL, cleanConsoles, hostQuiet, hostSide, needsInteractiveSsh, parseHostVersion, quitChecked, quitPanes, quitSave, type Consoles, type HostItem, type HostPane, type QuitRow } from "$lib/hosts";
  import HostUpdate from "$lib/HostUpdate.svelte";
  import { cleanHosts, cleanLabel, cleanSleepers, hostLabel, nextSlot, placeSleepers, retryIn, slotOf, type Host, type HostState, type Sleeper } from "$lib/remote";

  /// Per-pane data to restore (FR-45): profile and folder, no screen content (SEC-13).
  type Meta = {
    profile: string;
    cwd: string | null;
    agent: string;
    name: string;
    busy?: string | null;
    shell?: string | null; // process name of the pane shell (`zsh`), for the subtitle of an idle shell tab
    status?: string;
    waitingShell?: boolean;
    reason?: string;
    session?: string; // FR-53, FR-68: agent session id in the pane (Claude from Gembala; Codex/OpenCode/typed from the daemon)
    git?: any; // FR-55: git summary in the toolbar
    pastes?: string[]; // SEC-34: pasted images, deleted when the pane closes
    output?: boolean; // FR-56: there's output from an earlier agent session
    since?: number; // FR-40: when the process in a shell pane started running
    sig?: string; // FR-51: profile fingerprint when the pane was created
    roleWarn?: boolean; // FR-13: read-only role that can't be locked in this agent
    prev?: { profile: string; agent: string; session?: string; acct?: string }; // FR-45: old pane agent that can be resumed
    zoom?: number; // FR-34: this pane's zoom on top of the global zoom
    policy?: string; // SEC-5
    readable?: boolean; // SEC-21
    hist?: string; // FR-62: history key from the daemon, sent again when this pane comes back (rerun, daemon restart)
    from?: { boot: string; pane: number }; // FR-62: old pane (previous daemon) of a pane without `hist` (daemon from before keys)
    limit?: { reset_at: number | null; at_reset: boolean; left: number; queued: number; held?: { id: string; from: string; preview: string }[] } | null; // FR-93: the agent's own hook said it hit a limit
    limitAt?: number; // when the UI first saw `limit`
    loginStep?: string | null; // FR-32: next step as text when the agent's login failed
    ended?: { resume: string | null }; // FR-56: finished agent block with buttons, gone once a new process runs
    acct?: string; // FR-61: account id picked when the pane was created (used again on rerun)
    aliases?: string[]; // FR-79: old pane names, carried to the replacement pane so they stay addresses
    accountName?: string; // FR-61: account name from the daemon for the chip; empty = Utama
    accountId?: string; // FR-68: id of the running Claude account (`claude-<id>`); empty = Utama
    owner?: { name: string; id: string }; // FR-61: the running Claude session belongs to another account (Resume uses that account)
    login?: string; // FR-61: "log in to account …" card after the Login button
    saver?: boolean; // FR-27: the token saver is on for this pane (badge in the head)
    subagents?: number; // FR-101 item 1: subagents running, from Claude's SubagentStart/SubagentStop hooks (daemon count)
    model?: string; // FR-116 stage 2 (TECH 73): from the agent's status line, or what the pane was opened with
    effort?: string;
    ctx?: number; // context used, 0-100
    kind?: "commandcode"; // structured pane (no PTY); absent = terminal
    under?: number; // FR-107: the shell pane hidden under this structured pane (not in the tab tree); it comes back when this one closes
    ccModel?: string; // PLAN-CC-PANE: model/effort of the next structured run (empty = profile default)
    ccEffort?: string;
    ccResume?: string; // PLAN-CC-PANE phase 4: session to reopen once the new structured pane mounts
  };
  // FR-4/52: status dot + text label, not color alone (BRD section 11)
  const stText = (s?: string) => (s === "approve" ? tt(wordKey("approve")) : s === "blocked" || s === "done" || s === "working" ? tt(`status.${s}`) : "");
  // FR-52: tab color picked by the user (thin line on the left)
  const COLORS = ["red", "orange", "yellow", "green", "blue", "purple", "pink", "cyan", "brown"] as const; // label: color.<c>
  /// FR-44: a new workspace gets a color automatically: the one least used by other workspaces, starting with blue (Gembala.pen 02)
  const FIRST = "blue";
  const nextColor = (list: Ws[]) => {
    const used = (c: string) => list.filter((w) => w.color === c).length;
    return COLORS.reduce<string>((best, c) => (used(c) < used(best) ? c : best), FIRST);
  };
  /// agent running in the pane (from a profile or typed by hand); "" = none
  const agentOf = (p: number) => (AGENTS.includes(meta[p]?.busy ?? "") ? meta[p].busy! : "");
  /// the agent running in a pane by its profile name, also one typed in a shell pane ("shell-2 · Claude Code", not
  /// "· Shell"); the pane's own profile first when it is that agent (FR-87 banner, FR-101 split rows)
  /// agent of a pane: typed in a shell or the pane's own agent profile
  const paneAgent = (p: number) => agentOf(p) || (AGENTS.includes(meta[p]?.agent ?? "") ? meta[p].agent : "");
  const agentLabel = (p: number) => {
    const m = meta[p];
    if (!m) return "";
    const own = cfg?.values.profiles.find((x) => x.id === m.profile);
    const running = agentOf(p);
    return (running && own?.agent !== running && cfg?.values.profiles.find((x) => x.agent === running)?.name) || own?.name || m.profile;
  };
  /// FR-61: Claude account name of a pane running Claude; once another account exists, Utama gets a label too
  /// FR-78: by current config; a pane launched before a change keeps its old flags until it is restarted
  const addonsOf = (p: number) => activeAddons(cfg?.values.addons, agentOf(p), wsIdOf(p) ?? "", { none: tt("pane.addonNone"), only: tt("pane.addonOnly") });
  const acctOf = (p: number) =>
    meta[p]?.accountName || (agentOf(p) === "claude" && (cfg?.values.accounts ?? []).some((a) => a.agent === "claude") ? tt("acc.main") : "");
  /// Color submenu = swatch panel (Gembala.pen 08): colors, then the empty circle for no color; ring = current
  const colorMenu = (cur: string | null | undefined, set: (c: string | undefined) => void): MItem[] => [
    ...COLORS.map((c) => [tt(`color.${c}`), () => set(c), true, c, { on: cur === c }] as MItem),
    [tt("color.none"), () => set(undefined), true, "none", { on: !cur }],
  ];
  const rank = (s?: string) => ["working", "done", "approve", "blocked"].indexOf(s ?? "");
  /// status shown: a "done" that's already been seen fades (FR-40)
  const stat = (p: number) => {
    const s = ack[p] && meta[p]?.status === "done" && !meta[p]?.waitingShell ? "" : (meta[p]?.status ?? "");
    // FR-65/FR-87: a card waiting for your OK shows as its own status; a permission prompt in that pane goes first
    return s !== "blocked" && approvalOf(p) ? "approve" : s;
  };
  // FR-87: a pane that waits on you says the same word as the banner, bell and strip (a shell's password prompt has no reason)
  const paneStatusText = (p: number) =>
    meta[p]?.waitingShell ? `⌛ ${tt("status.shell")}`
    : stat(p) === "blocked" ? kindText(blockedKindOf(p), meta[p]?.reason ? (waitingReasonKey(meta[p].reason) ?? meta[p].reason) : "")
    : meta[p]?.reason ? tOr(waitingReasonKey(meta[p].reason) ?? meta[p].reason, meta[p].reason) : stText(stat(p));
  const worst = (ps: number[]): string => ps.reduce((a, p) => (rank(stat(p)) > rank(a) ? stat(p) : a), "");
  const tabStatus = (t: Tab) => worst(panes(t.tree));

  let wss = $state<Ws[]>([]);
  // FR-114: SSH hosts (saved in the layout) and their connection; a host pane's id carries its slot ($lib/remote)
  let hosts = $state<Host[]>([]);
  let hostVer = $state<Record<string, string>>({}); // gembala's version there, asked on every connection
  let hostUpdAsk = $state(""); // the update dialog, for this host
  let hostDel = $state("");
  let hostEdit = $state<{ name: string; to: string } | null>(null); // the shown name being typed in the sidebar
  /// "lost" because ssh wants a person (password, new host key) gets its own word and button
  const hostShown = (name: string): HostItem["state"] => {
    const st = hostState[name] ?? "connecting";
    return st === "lost" && needsInteractiveSsh(hostTry[name]?.why ?? "") ? "login" : st;
  };
  /// TECH 79.4 / pen 243: the host runs a newer Gembala this app can't talk to; asked once per host and version
  let hostNewerAsk = $state<string | null>(null);
  let hostNewerSeen = "";
  async function updateForHost() {
    hostNewerAsk = null;
    await call("update.check").catch(() => {});
    sidebar = true;
    updOpen = true;
  }
  const hostOld = (name: string) => hostState[name] === "ok" && !!hostVer[name] && !!appVer && newer(appVer, hostVer[name]);
  const hostPanes = (name: string): HostPane[] =>
    Object.keys(meta).map(Number).filter((p) => !dead[p] && !asleep[p] && hostOf(p)?.name === name)
      .map((pane) => ({ pane, title: wss.flatMap((w) => w.tabs).find((x) => panes(x.tree).includes(pane))?.title || meta[pane].cwd?.split("/").pop() || paneLabel(pane),
        name: meta[pane].name, status: meta[pane].status, busy: meta[pane].busy, what: (meta[pane].status && agentName(meta[pane].profile)) || meta[pane].busy || "" }));
  function hostMenu(e: MouseEvent, name: string) {
    e.preventDefault();
    const st = hostShown(name);
    const items: MItem[] = [];
    if (st === "login") items.push([tt("hostm.login"), () => hostTerminal(`ssh ${name} true`)]);
    if (st !== "ok" && st !== "connecting") items.push([tt(st === "off" ? "set.host.turnOn" : "hostm.retry"), () => setHostOff(name, false)]);
    items.push([tt("set.host.rename"), () => (hostEdit = { name, to: labelOf(name) })]);
    if (hostOld(name) && (!hostUpd[name] || hostUpd[name].err)) items.push([tt("hostm.update"), () => (hostUpdAsk = name)]);
    if (hostUpd[name]?.state === "wait") items.push([tt("hostm.updCancel"), () => delete hostUpd[name]]);
    items.push([tt("hostm.settings"), () => ((settingsSec = "host"), (settingsOpen = true))], "-");
    if (st !== "off") items.push([tt("set.host.turnOff"), () => setHostOff(name, true), true, undefined, { key: tt("hostm.keeps") }]);
    items.push([tt("hostm.remove"), () => (hostDel = name), true, undefined, { danger: true, key: tt("hostm.keeps") }]);
    menu = { x: e.clientX, y: e.clientY, items };
  }
  let hostsStart = $state(true); // FR-114 (9): connect the hosts when the app opens
  const labelOf = (name: string) => { const h = hosts.find((x) => x.name === name); return h ? hostLabel(h) : name; };
  let hostState = $state<Record<string, HostState>>({});
  let hostAsk = $state(false); // FR-114 mockup 43: add-host dialog
  let hostTry = $state<Record<string, { n: number; at: number; why: string }>>({}); // reconnect try count, next try (ms), last ssh error
  const hostOf = (p: number) => (slotOf(p) ? hosts.find((h) => h.slot === slotOf(p)) : undefined);
  // FR-125: panes a host still knows about but no longer runs (its daemon or the machine restarted); also `dead`,
  // so nothing polls or types into them. Never saved: every connect asks the host again.
  // FR-127: who opened panes from a terminal on each host, and the panes whose ssh session was just ended from here
  let consoles = $state<Record<string, Consoles>>({});
  let kicked = $state<Record<number, boolean>>({});
  const sshOn = (pane: number) => Object.values(consoles).flatMap((c) => c.sessions).find((s) => s.pane === pane);
  function setConsoles(host: string, v: unknown) {
    const c = cleanConsoles(v);
    if (!c) return void delete consoles[host];
    if (c.locked && !consoles[host]?.locked) say(tt("host.sshLocked", { host: labelOf(host) }));
    for (const s of c.sessions) if (s.pane) delete kicked[s.pane];
    consoles[host] = c;
  }
  async function kickSsh(pane: number, id: number) {
    const h = hostOf(pane);
    if (!h) return;
    try {
      await call("console.kick", { id }, h.name);
      kicked[pane] = true;
    } catch (e) {
      say(errText(e));
    }
  }
  // FR-114 (TECH 62.7): updating a host. "wait" = the user chose to update once everything there is quiet; kept only in this
  // window and only for this app version, so a closed app or a dropped host forgets it
  let hostUpd = $state<Record<string, { state: "wait" | "busy" | "error"; err?: string }>>({});
  async function updateHost(name: string, wait: boolean) {
    if (hostUpd[name]?.state === "busy") return;
    if (wait) return void (hostUpd[name] = { state: "wait" });
    const h = hosts.find((x) => x.name === name);
    if (!h) return;
    const waited = hostUpd[name]?.state === "wait";
    hostUpd[name] = { state: "busy" };
    try {
      await invoke("host_install", { name });
      // the copy took a while: someone may have started something in the meantime
      if (waited && !(await quietHost(name))) return void (hostUpd[name] = { state: "wait" });
      // the old daemon ends, its panes are asleep; the next connection starts the new one
      await call("daemon.stop", {}, name).catch(() => {});
      await new Promise((r) => setTimeout(r, 1500));
      delete hostUpd[name];
      await connectHost(h);
    } catch (e) {
      hostUpd[name] = { state: "error", err: errText(e) };
    }
  }
  async function quietHost(name: string) {
    const ids: number[] = await call("pane.list", {}, name);
    return hostQuiet(await Promise.all(ids.map((pane) => call("pane.info", { pane }).catch(() => null))));
  }
  let quietAsk = false;
  async function waitingUpdates() {
    if (quietAsk) return;
    quietAsk = true;
    for (const [name, u] of Object.entries(hostUpd)) {
      if (u.state !== "wait") continue;
      if (hostState[name] !== "ok") delete hostUpd[name];
      else if (await quietHost(name).catch(() => false)) await updateHost(name, false);
    }
    quietAsk = false;
  }
  let asleep = $state<Record<number, Sleeper>>({});
  let waking = $state<Record<number, string>>({}); // "" = starting, else why it failed
  /// the pane lives on a host this window can't reach now: its screen stays as last seen (mockup 45)
  const paneCut = (p: number) => { const h = hostOf(p); return !!h && hostState[h.name] !== "ok"; };
  let at = $state({ ws: 0, tab: 0 });
  let meta = $state<Record<number, Meta>>({});
  let blockedAt = $state<Record<number, number>>({}); // FR-65: sejak kapan pane butuh izin
  let approveAt = $state<Record<number, number>>({}); // FR-65: since when a card waits for your OK in that pane
  let statusAt = $state<Record<number, number>>({}); // FR-101: daemon status time, milliseconds in the UI
  let previews = $state<Record<number, string>>({}); // hook answer, RAM only (SEC-13)
  let quietAt = $state<Record<number, number>>({}); // FR-101: since when a pane is done or idle
  let now = $state(Date.now()); // FR-65: time waiting in the queue, refreshed every poll
  let ack = $state<Record<number, true>>({});
  const readStatus = new Set<number>(); // FR-87: panes whose status was read once since the UI connected
  let observingSince = 0; // FR-87: when this UI started reading pane status (unix ms)
  let labels = $state<Record<number, string>>({}); // FR-69: from the agent's terminal title; not in layout.json (SEC-13) // panes whose "done" status was already seen; cleared when the status changes
  let dead = $state<Record<number, true>>({}); // panes from another daemon run or already exited (negative id)
  let boot = $state(""); // state: the layout is saved again when a new daemon starts
  let zoomed = $state(false);
  let confirm = $state<{ pane: number; name: string; close: number[]; what: string } | null>(null);
  /// FR-46 / TECH 79.1 (pen 241): quit per machine. `agents` = agent panes per row, for the button's count
  let quitDlg = $state<{ rows: (QuitRow & { agents: number; working: number })[]; checked: Record<string, boolean>; remember: boolean; err?: string; busy?: boolean } | null>(null);
  const quitAsk = $derived(quitDlg ? 1 : 0);
  let quitHosts = $state<unknown>(undefined); // layout `quit_hosts`: the machines checked last time, when remembered
  let linkAsk = $state(""); // SEC-14: the real URL is shown before opening
  let zoom = $state(0); // FR-34 ⌘=/⌘- temporary on top of the config size; ponytail: per-pane zoom comes later
  let cfg = $state<Config | null>(null);
  let settingsOpen = $state(false);
  let settingsSec = $state("umum"); // section Settings opens on (the phone icon opens Telegram)
  let tgHosts = $state<Record<string, any>>({}); // FR-125: each host's own bot
  /// a host's bot stays quiet while the user is at this Mac; it can't see that itself
  async function tellHere() {
    const on = hosts.filter((h) => hostState[h.name] === "ok" && tgHosts[h.name]?.name);
    if (!on.length || !(await call("user.here").catch(() => null))?.here) return;
    for (const h of on) call("user.here", {}, h.name).catch(() => {});
  }
  let tg = $state<any>({ state: "off" }); // FR-80: Telegram bot status from the daemon
  let usageRows = $state<UsageRow[]>([]); // FR-102: daemon-owned usage readings; old daemons return no rows
  let hintReset = $state(0);
  // FR-82: newer release on GitHub (daemon checks); "Lewatin versi ini" remembers one version on this Mac
  let upd = $state<Upd | null>(null);
  let appVer = $state("");
  let whatsNew = $state<ReleaseNotes[] | null>(null);
  /// FR-103: the card opened itself on an upgrade (only that one names the releases it skipped)
  let whatsNewAuto = $state(false);
  const SEEN_VERSION = "gembala.seen_version";
  let seenVersion = $state((() => { try { return localStorage.getItem(SEEN_VERSION) ?? ""; } catch { return ""; } })());
  let restored = $state(false);
  /// FR-103: restore found no layout = a new install, where the welcome card (FR-43) stands in for this one
  let freshInstall = $state(false);
  function saveSeenVersion(version: string) {
    seenVersion = version;
    try { localStorage.setItem(SEEN_VERSION, version); } catch {}
  }
  function dismissWhatsNew() {
    saveSeenVersion(appVer);
    whatsNew = null;
  }
  function openWhatsNew() {
    whatsNewAuto = false;
    whatsNew = sections(changelog, "", appVer, i18n.lang);
  }
  let updOpen = $state(false);
  const SKIP = "gembala.update.lewati";
  let skipped = $state((() => {
    try {
      return localStorage.getItem(SKIP) ?? "";
    } catch {
      return "";
    }
  })());
  const updNew = $derived(!!upd?.latest && newer(upd.latest, appVer) && upd.latest !== skipped);
  function skipUpdate() {
    skipped = upd?.latest ?? "";
    updOpen = false;
    try {
      localStorage.setItem(SKIP, skipped);
    } catch {}
  }
  let cfgSeen = $state(""); // config errors already dismissed (FR-42 card)
  let picker = $state<{ items: (Profile & { missing: boolean; key: string; label: string; account?: string })[]; sel: number } | null>(null);
  let sidebar = $state(true);
  const SIDE_MIN = 240;
  let sideW = $state(280); // FR-52: sidebar width, saved in the layout
  // FR-129 (TECH 78.2): Lengkap or Ringkas (folded stays `sidebar`), what the rows show, and the "needs you" filter (not saved)
  let sideSize = $state<SideSize>("full");
  let sideShow = $state<SideShow>({ load: true, model: true, quota: true });
  let needOnly = $state(false);
  let pal = $state<{ q: string; sel: number; keys: [string, string, string][] } | null>(null); // FR-39 palet
  /// `line` = insertion line (screen coordinates) where it drops
  let dragging = $state<{ kind: "tab" | "ws"; wi: number; ti: number; over: { wi: number; ti: number; pin?: boolean }; line: { top: number; left: number; width: number } } | null>(null);
  /// FR-37: drag a pane head; `zone` = highlight box (screen coordinates) + target label
  // pen 10R: `src` = the dragged pane's box, dimmed with "<name> lagi dipindah" and the hint line under the grid
  let paneDrag = $state<{ zone: { left: number; top: number; width: number; height: number; label: string; bad?: boolean } | null; src?: { left: number; top: number; width: number; height: number; name: string; hint: { left: number; top: number; width: number } } } | null>(null);
  let chipDrag = $state<{ from: number; over: number } | null>(null); // FR-101 varian B: reorder chips in the grid strip
  let editing = $state<{ kind: "tab" | "ws" | "pane"; id: string; value: string } | null>(null);
  let renameError = $state("");
  let welcome = $state<Agent[] | null>(null); // FR-43: short card on first open
  // FR-119 pen 95: the agent whose install steps are open (null = the first) and whether the less common ones show
  let welOpen = $state<string | null>(null);
  let welMore = $state(false);
  const MAIN_AGENTS = ["claude", "codex", "opencode", "omp"];
  let upgrade = $state<{ daemon: string; app: string; panes: number } | null>(null); // FR-21
  let wsAsk = $state<{ wi: number; busy: number } | null>(null); // FR-44: delete a workspace that's still running
  let rich = $state<{ pane: number; text: string; files?: string[]; error?: string; args?: any } | null>(null); // FR-14; files = attachment chips (pen 04)
  let changes = $state<{ pane: number; diff: any; turns?: any[]; turn?: number | null; ask?: any; act?: any } | null>(null); // FR-22, FR-70, FR-23
  let mdPanel = $state<{ pane: number; path: string } | null>(null);
  /// FR-126: Panel Folder of a pane; `dir` null = the pane's folder now. A file opened from it shows in the md panel
  /// on top, and closing that comes back to the list.
  let folderPanel = $state<{ pane: number; dir: string | null } | null>(null);
  let mdRaw = $state(false);
  let mdDirty = $state(false);
  let mdEditing = $state(false);
  let mdPending: { pane: number; path: string } | null = $state(null);
  let mdSwitchAsk = $state(false);
  let mdPicker = $state(false);
  let mdPickerPath = $state("");
  let outputOf = $state<number | null>(null); // FR-56

  const ui = $derived(cfg?.values.ui ?? UI_DEFAULT);
  /// FR-97: everyday words and folded technical fields; the question is asked once while the mode is "ask"
  const simple = $derived(ui.mode === "simple");
  const askMode = $derived(!!cfg && ui.mode === "ask");
  const setMode = (m: "simple" | "full") => call("config.set", { section: "ui", key: "mode", value: m }).catch(() => {});
  const ws = $derived(wss[at.ws]);
  const tab = $derived(ws?.tabs[at.tab]);
  const owner = $derived(tab?.parent ? ws?.tabs.find((t) => t.id === tab.parent) : null);
  /// FR-101 varian B (TECH 37): the active tab is shown as a grid when it is an owner with a `grid`, or a helper listed in it
  const gridOwner = $derived.by(() => {
    const root = owner ?? tab;
    return root?.grid && (root === tab || root.grid.includes(tab!.id)) ? root : null;
  });
  const gridTabs = $derived(gridOwner ? gridOwner.grid!.flatMap((id) => ws?.tabs.find((t) => t.id === id) ?? []) : []);
  const gridBox = $derived(gridRects(gridTabs.length, gridOwner?.gridRows, gridOwner?.gridRatio));
  const gridDivs = $derived(gridLines(gridTabs.length, gridOwner?.gridRows, gridOwner?.gridRatio));
  /// popover "Jejerin": `ids` = helpers ticked so far; the owner is always in
  let jejerin = $state<{ owner: string; ids: string[]; pos?: { left: number; top: number } } | null>(null);
  const setGrid = (o: Tab, ids: string[] | undefined) => { o.grid = ids; if (!ids) { o.gridRows = undefined; o.gridRatio = undefined; } };
  const helpersOf = (o: Tab) => ws?.tabs.filter((t) => t.parent === o.id) ?? [];
  const openJejerin = (e?: MouseEvent) => {
    const o = owner ?? tab;
    if (!o || o.parent || !helpersOf(o).length) return;
    const r = (e?.currentTarget as HTMLElement | undefined)?.getBoundingClientRect();
    const pos = r && { left: Math.max(8, Math.min(r.left + r.width / 2 - 140, innerWidth - 288)), top: r.bottom + 6 };
    jejerin = { owner: o.id, ids: (o.grid ?? []).filter((id) => id !== o.id), pos };
  };
  const toggleJejerin = () => (jejerin ? (jejerin = null) : openJejerin());
  const applyJejerin = () => {
    const o = ws?.tabs.find((t) => t.id === jejerin?.owner);
    if (o && jejerin && jejerin.ids.length) { setGrid(o, cleanGrid({ ...o, grid: [o.id, ...jejerin.ids] }, ws!.tabs)); at = { ws: at.ws, tab: ws!.tabs.indexOf(o) }; }
    jejerin = null;
  };
  /// leave the grid: back to one screen on the tab that has focus
  const singleScreen = () => {
    if (!gridOwner || !ws) return;
    const back = tab ?? gridOwner;
    setGrid(gridOwner, undefined);
    at = { ws: at.ws, tab: ws.tabs.indexOf(back) };
  };
  const leaveGrid = (o: Tab, id: string) => {
    if (id === o.id) return;
    setGrid(o, cleanGrid({ ...o, grid: o.grid!.filter((x) => x !== id) }, ws!.tabs));
    if (tab?.id === id) at = { ws: at.ws, tab: ws!.tabs.indexOf(o) };
  };
  /// FR-116: "done" counts until that pane is seen, like the status text of its own row
  const asDot = (s: string): HelperDot => (s in { blocked: 1, approve: 1, working: 1, done: 1 } ? (s as HelperDot) : "idle");
  const helperDot = (t: Tab) => asDot(stat(t.focus));
  const hasGridOf = (t: Tab) => !t.parent && !!t.grid;
  const TIP_KEY = "gembala.hint.helper";
  let latestHelper = $state<{ id: string; parent: string } | null>(null);
  let helperTip = $state((() => { try { return localStorage.getItem(TIP_KEY) !== "done"; } catch { return true; } })());
  const dismissHelperTip = () => { helperTip = false; try { localStorage.setItem(TIP_KEY, "done"); } catch {} };
  const openTab = (wi: number, t: Tab) => {
    at = { ws: wi, tab: wss[wi].tabs.indexOf(t) };
    if (latestHelper?.id === t.id) latestHelper = null;
    zoomed = false;
    rshow = null;
  };
  const goOwner = () => { if (owner && ws) openTab(at.ws, owner); };
  const nextHelper = (step: number) => {
    const root = owner ?? tab;
    const kids = ws?.tabs.filter((t) => t.parent === root?.id) ?? [];
    if (!kids.length) return;
    const i = kids.findIndex((t) => t.id === tab?.id);
    openTab(at.ws, kids[i < 0 ? (step > 0 ? 0 : kids.length - 1) : (i + step + kids.length) % kids.length]);
  };
  /// status word and its time apart: a narrow rail (FR-116) keeps the word and moves the time to the tooltip
  const statusParts = (p: number): { word: string; age: string } => {
    const s = meta[p]?.status;
    const since = (at?: number) => ago(now - (at ?? now));
    if (stat(p) === "approve") return { word: tt(wordKey("approve")), age: since(approveAt[p]) };
    if (s === "blocked") return { word: paneStatusText(p) || tt("status.blocked"), age: since(blockedAt[p]) };
    if (s === "working" && statusAt[p]) return { word: tt("helper.workingFor", { time: "" }).trim(), age: since(statusAt[p]) };
    if (s === "done" && quietAt[p])
      return now - quietAt[p] >= 86_400_000
        ? { word: tt("helper.finishedYesterday"), age: "" }
        : { word: tt("helper.finishedAt", { time: "" }).trim(), age: new Date(quietAt[p]).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" }) };
    if (s === "idle" && quietAt[p]) return { word: tt("helper.idleFor", { time: "" }).trim(), age: since(quietAt[p]) };
    return { word: s === "done" ? tt("status.done") : paneStatusText(p) || tt("status.idle"), age: "" };
  };
  const helperStatus = (p: number) => {
    const { word, age } = statusParts(p);
    return age ? `${word}${stat(p) === "blocked" ? " · " : " "}${age}` : word;
  };
  const helperBlocked = (t: Tab) => meta[t.focus]?.status === "blocked";
  /// a blocked pane in two words; what it asks for (a tool name) is in the tooltip and the "Needs you" box
  const needWord = (p: number) => kindText(blockedKindOf(p), "");
  /// FR-119: the right end of a sidebar row: what the pane is doing, as an icon and a time, or in `words`
  const END_ICON: Record<string, IconName> = { blocked: "hand", approve: "message", done: "check", stuck: "timer" };
  function rowEnd(p: number, words = simple): { st: string; icon?: IconName; text: string } {
    if (paneCut(p)) return { st: "", text: tt("side.alive") };
    const st = stat(p);
    if (setups[p] && setups[p].state !== "canceled") return setups[p].code !== undefined || setups[p].copyFailed ? { st: "stuck", text: tt("wts.stateBad") } : { st: "working", text: tt("wts.state") };
    const limit = meta[p]?.limit;
    if (limit && st !== "blocked" && st !== "approve") return { st: "stuck", icon: "timer", text: limit.reset_at ? tt("side.limitAt", { time: resetClock(limit.reset_at) }) : tt("side.limit") };
    const { word, age } = statusParts(p);
    const seen = !st && meta[p]?.status === "done";
    if ((!st || st === "idle") && !seen) return { st: "", text: paneAgent(p) ? tt("side.idle") : "" };
    return { st, icon: END_ICON[seen ? "done" : st], text: words ? (st === "blocked" ? needWord(p) : `${word} ${age}`.trim()) : age || word };
  }
  const boxDot = (p: number, dot: string) => (meta[p]?.limit && dot !== "blocked" && dot !== "approve" ? "stuck" : dot);
  const hostName = (p: number) => { const h = hostOf(p); return h ? hostLabel(h) : tt("host.thisMac"); };
  /// FR-116 item 5. A helper that moves to another workspace loses its owner (moveTab), so today only the host can differ
  const relLink = (w: Ws, owner: number, child: number) => crossLink({ ws: w.name, host: hostName(owner) }, { ws: w.name, host: hostName(child) });
  // FR-101 item 1: a hand-split tab lists its agents and busy shells; a helper hangs under the pane that opened it
  const splitOf = (t: Tab) => (t.parent ? null : splitRows(panes(t.tree), (p) => !!paneAgent(p), (p) => !!meta[p]?.busy || meta[p]?.status === "blocked"));
  const helperRows = (w: Ws) =>
    subtabRows(shown(w.tabs), (t) => t.id === tab?.id, (t, p) => (simple ? 0 : (meta[p ?? t.focus]?.subagents ?? 0)), splitOf);
  // FR-101 (4): only tabs on screen hold an xterm; every other tab is detached (the daemon keeps its panes and history),
  // so opening a tab re-attaches it from the daemon snapshot — scroll position and selection start fresh (TECH 24).
  // Phase 2: message drawer, manual send, message engine data from the daemon
  let drawer = $state(false);
  // FR-92: the right column has two tabs, the message box and the task panel
  let drawerTab = $state<"msgs" | "tasks">("msgs");
  let taskData = $state<Task[]>([]);
  const taskN = $derived(openCount(taskData));
  /// each door names its tab; a door for the tab that is already open closes the column, one for the other tab switches
  function openDrawer(tab: "msgs" | "tasks", toggle = true) {
    const same = drawer && drawerTab === tab;
    drawerTab = tab;
    drawer = toggle ? !same : true;
    if (drawer) ((flow = false), refreshMsgs());
  }
  // FR-16, FR-26, FR-73: harness. `runs` = latest run per workspace id (the daemon pushes harness.state)
  let newTask = $state(false);
  let newTaskText = $state(""); // pen 208: the box opens with this once
  $effect(() => void (newTask || (newTaskText = "")));
  // 3b: the recipe card builder is a sidebar tab, but not a pane tab: it lives outside `ws.tabs`, so the Jejerin grid, LIVE_TABS,
  // pane.attach and layout.json never see it (it is session only). `rshow` remembers which pane tab was current, so picking any
  // pane tab (any `at = {…}` is a new object, even to the same tab) hides the builder without every caller having to know about it.
  let rtabs = $state<RTab[]>([]);
  let rshow = $state.raw<{ key: string; at: typeof at } | null>(null);
  const showKey = $derived(rshow && rshow.at === at && rtabs.some((x) => x.key === rshow!.key) ? rshow.key : null);
  const rrefs: Record<string, { leave: () => void } | undefined> = {};
  const agentNames = $derived(Object.fromEntries((cfg?.values.profiles ?? []).filter((p) => p.agent !== "shell").map((p) => [p.agent, `${GLYPH[p.agent] ?? ""} ${p.name}`.trim()])));
  function openRecipeTab(rid: string, tpl = "") {
    const w = ws;
    if (!w) return;
    const r = openRecipe(rtabs, w.id, rid, tpl, uid());
    rtabs = r.tabs;
    at = { ws: wss.indexOf(w), tab: Math.max(0, Math.min(at.tab, w.tabs.length - 1)) };
    w.collapsed = false;
    rshow = { key: r.key, at };
  }
  const showRecipe = (key: string, wi: number) => {
    at = { ws: wi, tab: Math.max(0, Math.min(at.ws === wi ? at.tab : 0, wss[wi].tabs.length - 1)) };
    rshow = { key, at };
  };
  /// ×: the builder asks first when there are unsaved changes (same question as its own back button)
  function closeRecipe(key: string, wi: number) {
    showRecipe(key, wi);
    rrefs[key]?.leave();
  }
  const stepProfiles = $derived((cfg?.values.profiles ?? []).filter((p) => p.agent !== "shell").map((p) => ({ id: p.id, name: p.name, agent: p.agent })));
  /// B4 Tahap kustom: the agent tab "Rumuskan tahap" opens next to the builder, which stays on screen (the page keeps `rshow` on the new `at`)
  async function formulateStep(key: string, profile: string, need: string, model = "", effort = "") {
    const wi = wss.findIndex((w) => w.id === rtabs.find((x) => x.key === key)?.ws);
    if (wi < 0) return null;
    // pen 181: the model and effort picked under "Dirumusin pakai" go on the launch (pane.create checks them)
    const pane = await newTab(profile, wi, undefined, { model: model || undefined, effort: effort || undefined }).catch(() => 0);
    if (!pane) return null;
    const t = wss[wi].tabs[at.tab];
    if (t) t.title = tt("rb.cu.tab");
    drafting[pane] = key;
    showRecipe(key, wi);
    const d = await call("recipe.step_draft_new", { pane, need }).catch(() => null);
    if (!d?.draft) return null;
    return { draft: d.draft as string, pane, who: stepProfiles.find((p) => p.id === profile)?.name ?? profile, at: meta[pane]?.name ?? "", brief: (d.brief as string) ?? "" };
  }
  /// pen 26R: panes opened to formulate a stage, and the recipe tab whose form they fill
  let drafting = $state<Record<number, string>>({});
  /// pen 18R: the run whose current stage drives this pane (typing into it waits until the user takes over)
  const heldBy = (pane: number) => Object.values(runs).find((r) => r.state === "running" && r.current != null && r.steps[r.current]?.pane === pane);
  const dropRecipe = (key: string) => ((rtabs = rtabs.filter((x) => x.key !== key)), delete rrefs[key]);
  let flow = $state(false);
  let runs = $state<Record<string, Snap>>({});
  const runOwner: Record<string, string> = {}; // run id -> owner tab id, for stages opened after the first
  let msgData = $state<any>(null);
  let compose = $state<{ to: number | null; body: string; force: boolean; error: string } | null>(null);
  async function refreshMsgs() {
    const picked = new Map((msgData?.opens ?? []).map((o: any) => [o.id, o]));
    msgData = await call("msg.list").catch(() => msgData);
    taskData = (await call("task.list").catch(() => ({ tasks: taskData })))?.tasks ?? taskData;
    // FR-75: a model/effort the user changed on an open card survives the refresh
    for (const o of msgData?.opens ?? []) {
      const p: any = picked.get(o.id);
      if (p) Object.assign(o, { model: p.model, effort: p.effort });
    }
  }
  const pendingFor = (pane: number) => (msgData?.pending ?? []).filter((m: any) => m.to === meta[pane]?.name);
  /// FR-75: agent asked for an agent that isn't open; the card sits in the asking pane
  const opensFor = (pane: number) => (msgData?.opens ?? []).filter((o: any) => o.from_pane === pane);
  /// FR-65/FR-87: the card waiting for your OK in this pane, said without its content: a message from another pane, an
  /// agent asking to open one (FR-75), or a harness gate. `""` = nothing waits.
  const approvalOf = (pane: number) => {
    const m = pendingFor(pane)[0];
    if (m) return tt("appr.msg", { from: m.from });
    const o = opensFor(pane)[0];
    if (o) return tt("appr.open", { target: o.target });
    return Object.values(runs).some((r) => r.state === "gate" && stagePanes(r).some((x) => x.pane === pane && x.step === r.gate)) ? tt("appr.gate") : "";
  };
  /// FR-86: an agent asked to close another pane; the card sits in the asking pane too
  const closesFor = (pane: number) => (msgData?.closes ?? []).filter((c: any) => c.from_pane === pane);
  const whatsNewBlocked = $derived(askMode || !!welcome || Object.values(meta).some((m) => m.status === "blocked") || !!confirm || !!linkAsk || !!quitAsk || !!wsAsk || !!(msgData?.pending?.length || msgData?.opens?.length || msgData?.closes?.length || msgData?.held?.length));
  const openWho = (o: any) => {
    const p = cfg?.values.profiles.find((x) => x.id === o.profile);
    const accs = cfg?.values.accounts ?? [];
    const acct = o.account || wss.find((w) => w.id === o.workspace)?.accounts?.[p?.agent ?? ""] || "";
    const name = acct && acct !== "utama" ? accs.find((a) => a.id === acct)?.name : accs.some((a) => a.agent === p?.agent) ? tt("acc.main") : "";
    return [p?.name ?? o.profile, name].filter(Boolean).join(" · ");
  };
  const agentForOpen = (o: any) => cfg?.values.profiles.find((x) => x.id === o.profile)?.agent;
  /// FR-101: a helper gets its own tab under the asker's tab; the asker's focus stays put.
  /// FR-75 requests being opened right now: a second click (card, drawer, double click) must not open a second pane
  const opening = new Set<string>();
  type ModelChoices = { models: { id: string; label: string }[]; source: string };
  let openModels = $state<Record<string, ModelChoices>>({});
  const modelLogin = (o: any) => {
    const p = cfg?.values.profiles.find((x) => x.id === o.profile);
    return o.account || wss.find((w) => w.id === o.workspace)?.accounts?.[p?.agent ?? ""] || p?.account || "utama";
  };
  const modelKey = (o: any) => JSON.stringify([agentForOpen(o), modelLogin(o)]);
  const modelsForOpen = (o: any) => {
    const choices = openModels[modelKey(o)];
    return (choices?.models ?? []).map((m) => ({ ...m, label: choices.source === "alias" ? tt("open.latestModel", { model: m.label.charAt(0).toUpperCase() + m.label.slice(1) }) : m.label }));
  };
  async function refreshOpenModels(key: string) {
    const [agent, account] = JSON.parse(key);
    if (!agent) return;
    const result = await call("models.list", { agent, account }).catch(() => null);
    if (result) openModels[key] = result;
  }
  $effect(() => {
    const keys = new Set<string>((msgData?.opens ?? []).map(modelKey));
    untrack(() => { for (const key of keys) void refreshOpenModels(key); });
  });
  let openEfforts = $state<string[]>([]);
  async function approveOpen(o: any) {
    const w = wss.find((w) => w.tabs.some((x) => panes(x.tree).includes(o.from_pane)));
    const t = w?.tabs.find((x) => panes(x.tree).includes(o.from_pane));
    if (!t || opening.has(o.id) || !(msgData?.opens ?? []).some((x: any) => x.id === o.id)) return;
    opening.add(o.id);
    try {
      let cwd: string | undefined = o.cwd || undefined;
      // FR-71 + FR-75: "in a worktree" = a new worktree of the asker's repo first, the helper opens there
      if (o.worktree) {
        const name = `${o.profile}-${Date.now().toString(36).slice(-4)}`;
        // FR-133 (7): no `copy` = what the user chose to remember for this repo, or nothing
        const wr = await makeWorktree({ pane: o.from_pane, name });
        if (wr.error) return void say(tOr(`wt.err.${wr.error}`, errText(wr.error, wr.args)));
        cwd = wr.dir;
        const run = runOf(wr, Date.now());
        if (run) {
          const shell = await createPane({ workspace: o.workspace, cwd });
          w!.tabs.splice(w!.tabs.indexOf(t) + 1 + w!.tabs.filter((x) => x.parent === t.id).length, 0, { id: uid(), title: name, tree: { pane: shell }, focus: shell, parent: t.id, opener: o.from_pane });
          if (!(await prepared(shell, run, agentName(o.profile)))) return;
          const over = await swapToProfile(shell, o.profile, o.account || undefined, false, { under: true, cwd, model: o.model, effort: o.effort });
          if (over === undefined) return;
          quietAt[over] = Date.now();
          const r = await call("open.approve", { id: o.id, pane: over }).catch((e) => ({ error: String(e) }));
          if (r?.error) call("pane.close", { pane: over }).catch(() => {});
          return;
        }
      }
      const id = await createPane({ workspace: o.workspace, profile: o.profile, account: o.account || undefined, cwd, model: o.model, effort: o.effort });
      quietAt[id] = Date.now();
      const child: Tab = { id: uid(), title: "", tree: { pane: id }, focus: id, parent: t.id, opener: o.from_pane };
      w!.tabs.splice(w!.tabs.indexOf(t) + 1 + w!.tabs.filter((x) => x.parent === t.id).length, 0, child);
      const r = await call("open.approve", { id: o.id, pane: id }).catch((e) => ({ error: String(e) }));
      // refused (already answered, gone): the pane would sit there unowned, so it goes again
      if (r?.error) {
        w!.tabs.splice(w!.tabs.indexOf(child), 1);
        delete quietAt[id];
        call("pane.close", { pane: id }).catch(() => {});
      } else latestHelper = { id: child.id, parent: t.id };
    } finally {
      opening.delete(o.id);
      refreshMsgs();
    }
  }
  const wsIdOf = (pane: number) => wss.find((w) => w.tabs.some((t) => panes(t.tree).includes(pane)))?.id ?? ws?.id;
  /// status panel (FR-10): every pane in the active workspace
  const rows = $derived(
    (ws?.tabs ?? [])
      .flatMap((t) => panes(t.tree))
      .filter((p) => !dead[p] && meta[p])
      .map((p) => ({ pane: p, name: meta[p].name, agent: meta[p].agent || "shell", status: meta[p].status, policy: meta[p].policy, readable: meta[p].readable })),
  );
  // send targets: agent panes other than the focused one, including agents typed by hand in a shell pane (status tracked by the daemon)
  const targets = $derived(rows.filter((r) => r.pane !== tab?.focus && (r.agent !== "shell" || r.status)));

  /// Manual send from the user (⌘⇧K, FR-57); "" = sent, otherwise an error code (its text goes through errText when shown)
  async function sendMsg(to: number, body: string, force: boolean): Promise<string> {
    try {
      await call("msg.send", { to, body, force });
      refreshMsgs();
      say(tt("main.sent", { name: meta[to]?.name ?? "agent" }));
      return "";
    } catch (e) {
      return String(e);
    }
  }

  async function sendCompose() {
    if (!compose || compose.to === null) return;
    const error = await sendMsg(compose.to, compose.body, compose.force);
    if (!error) compose = null;
    else if (compose) compose.error = error;
  }

  // FR-59: Warp-style input editor in a shell pane waiting at the prompt (OSC 133 markers from FR-58)
  const editorOn = $derived(ui.input_editor); // [ui] input_editor: the daemon also hides the zsh prompt of new panes
  let atPrompt = $state<Record<number, boolean>>({});
  let draft = $state<Record<number, string>>({});
  const history: string[] = []; // ponytail: app session history only; zsh history stays on the terminal's ↑
  let hi = -1;
  const editorShown = (pane: number) => editorOn && atPrompt[pane] && !dead[pane] && lempar?.pane !== pane;
  /// text is sent as bracketed paste (multiple lines don't run one by one); ESC/C0/C1 dropped like FR-14
  function toShell(pane: number, text: string, enter: boolean) {
    const clean = text.replace(/[\x00-\x08\x0b-\x1f\x7f-\x9f]/g, "");
    const body = clean ? `\x1b[200~${clean}\x1b[201~` : "";
    call("pane.write", { pane, data: b64(new TextEncoder().encode(body + (enter ? "\r" : ""))) });
  }
  let editorErr = $state<Record<number, string>>({});
  async function runDraft(pane: number) {
    const text = draft[pane] ?? "";
    // `@name message` = hand off to that agent (FR-57); text starting with `@` is never run by the shell
    const m = /^@([\w.-]*)\s*([\s\S]*)$/.exec(text);
    if (m) {
      const to = targets.find((r) => [r.name, r.agent, meta[r.pane]?.busy ?? ""].includes(m[1]));
      if (!to) return void (editorErr[pane] = tt("main.noAgent", { name: m[1] }));
      if (!m[2].trim()) return void (editorErr[pane] = tt("main.writeAfter", { name: to.name }));
      const error = await sendMsg(to.pane, m[2], false);
      if (error) return void (lempar = { pane, to: to.pane, name: to.name, body: m[2], error });
      draft[pane] = "";
      return;
    }
    if (text.trim() && history.at(-1) !== text) history.push(text);
    if (history.length > 200) history.shift();
    hi = -1;
    // FR-107: bare `cmd` / `agy` / `omp` (or the resume form of a card) leaves the shell log: the first plain profile
    // (cc.create refuses args/secrets) opens in a pane over this one, structured when its switch is on, else a terminal;
    // the shell and its log wait behind it and come back when the agent exits
    const open = agentOpen(text);
    const profile = open
      ? cfg?.values.profiles.find((p) => p.agent === open.agent && !p.args?.length && !p.secret_env?.length && ((p.permission ?? "default") === "default" || (open.agent === "omp" && p.permission === "auto")))
      : undefined;
    if (open && profile) {
      draft[pane] = "";
      const structured = structuredOn(open.agent) && !open.resume;
      const opened = swapToProfile(pane, profile.id, undefined, false, structured ? { kind: "commandcode" } : { under: true, session: open.session, resume: open.resume });
      if (await opened.then(() => true, () => false)) return;
      draft[pane] = text; // create failed: run the original command in the shell
    }
    draft[pane] = "";
    atPrompt[pane] = false; // shows again at the next prompt
    toShell(pane, text, true);
  }
  // FR-59: "Start" panel in a shell pane that hasn't run anything yet
  let ran = $state<Record<number, boolean>>({});
  let installed = $state<string[]>([]); // installed agents (agents.detect), filled when the app opens
  const usageActive = $derived(Object.entries(meta).filter(([id]) => !dead[+id]).map(([, m]) => ({ agent: AGENTS.includes(m.busy ?? "") ? m.busy! : m.agent, login: m.acct || m.accountId || "utama" })));
  /// focused pane that shows the FR-59 Start panel (the welcome card joins it); null = none
  const startHere = $derived(tab && editorShown(tab.focus) && !ran[tab.focus] && !draft[tab.focus] ? tab.focus : null);
  // FR-61: one button per account when that agent has accounts besides Utama (like the palette)
  const startProfiles = $derived(
    (cfg?.values.profiles ?? [])
      .filter((p) => p.agent !== "shell" && installed.includes(p.agent))
      .flatMap((p) => {
        const own = (cfg?.values.accounts ?? []).filter((a) => a.agent === p.agent);
        const base = { ...p, key: p.id, label: p.name, account: undefined as string | undefined };
        return own.length ? [{ id: "utama", name: tt("acc.main") }, ...own].map((a) => ({ ...base, key: `${p.id}:${a.id}`, label: `${p.name} · ${a.name}`, account: a.id })) : [base];
      }),
  );
  // FR-72: agents with their own session picker (OpenCode has none from the command line)
  const pickable = $derived(startProfiles.filter((p) => ["claude", "codex", "omp", "commandcode"].includes(p.agent)));
  // FR-71: agent in a new worktree (pen screen 07): name, folder (default `<repo>.<name>`), profile
  // TECH 75.4: `parent` = folder picked with the button next to Folder; the worktree goes in it as <parent>/<name>
  let wt = $state<{ pane: number; wi: number; root: string; name: string; dir: string; dirSet: boolean; prof: number; err: string; parent?: string; plan: WtPlan | null; busy?: boolean } | null>(null);
  const wtDir = (w: { root: string; name: string; parent?: string }) => (w.parent ? `${w.parent}/${w.name.trim()}` : `${w.root}.${w.name.trim()}`);
  async function pickWtParent() {
    const path = await invoke<string | null>("pick_folder").catch(() => null);
    if (path && wt) Object.assign(wt, { parent: path, dirSet: false, dir: wtDir({ ...wt, parent: path }) });
  }
  // worktree errors have their own wording (wt.err.<code>), anything else goes through errText
  function openWorktree(wi = at.ws) {
    const w = wss[wi];
    const pane = wi === at.ws ? tab?.focus : w?.tabs[0]?.focus;
    const root = pane === undefined ? "" : meta[pane]?.git?.root;
    if (pane === undefined || !root) return say(tt("wt.err.not_repo"));
    const name = `agent-${(w.tabs.length + 1).toString()}`;
    wt = { pane, wi, root, name, dir: `${root}.${name}`, dirSet: false, prof: 0, err: "", plan: null };
    const mine = wt;
    // a host with an older Gembala can't list them: the dialog is then what it was
    call("git.worktree_plan", { pane }).then((r) => wt?.pane === mine.pane && wt.root === mine.root && !wt.plan && (wt.plan = planOf(r))).catch(() => {});
    tick().then(() => document.querySelector<HTMLInputElement>(".wtdlg input")?.select());
  }
  async function createWorktree() {
    if (!wt || wt.busy) return;
    const p = startProfiles[wt.prof];
    const { plan, wi, name } = wt;
    Object.assign(wt, { busy: true, err: "" });
    const choice = plan ? { copy: plan.files.filter((f) => f.on).map((f) => f.path), cmd: plan.cmd, remember: plan.keep } : {}; // not listed yet: what is remembered, as for a helper
    const r = await makeWorktree({ pane: wt.pane, name: name.trim(), dir: wt.dirSet ? wt.dir : undefined, ...choice });
    if (r.error) return void (wt && Object.assign(wt, { busy: false, err: tOr(`wt.err.${r.error}`, errText(r.error, r.args)) }));
    wt = null;
    const run = runOf(r, Date.now());
    if (!run) {
      await newTab(p?.id, wi, p?.account, { cwd: r.dir, from_pane: undefined });
      return say(`Worktree ${home(r.dir)} · branch ${r.branch}`);
    }
    // FR-133 (pen 323): the command runs in a plain shell of the worktree; the agent then opens over it
    const shell = await newTab(undefined, wi, undefined, { cwd: r.dir, from_pane: undefined });
    const tb = wss[wi]?.tabs.find((x) => panes(x.tree).includes(shell));
    if (tb) tb.title = name.trim();
    if (await prepared(shell, run, p?.label ?? "agent")) await swapToProfile(shell, p.id, p.account, false, { under: true, cwd: r.dir });
  }
  async function makeWorktree(a: Record<string, unknown>): Promise<any> {
    const ask = (m: string) => call(m, a).catch((e) => ({ error: String(e?.message ?? e) }));
    const r = await ask("git.worktree_setup");
    return /unknown_method/.test(r.error ?? "") ? ask("git.worktree_add") : r;
  }
  // FR-133: worktrees being made ready, by the shell pane in them. `go` answers the one waiting to start the agent.
  let setups = $state<Record<number, WtRun & { agent: string }>>({});
  const setupGo: Record<number, (start: boolean) => void> = {};
  /// true = start the agent over this shell now; false = called off, or the pane is gone
  function prepared(pane: number, run: WtRun, agent: string): Promise<boolean> {
    setups[pane] = { ...run, agent };
    if (run.state === "run") void runSetup(pane);
    return new Promise((done) => (setupGo[pane] = done));
  }
  function endSetup(pane: number, start: boolean) {
    delete setups[pane];
    setupGo[pane]?.(start);
    delete setupGo[pane];
  }
  const atPromptSoon = async (pane: number, ms: number) => {
    for (const t0 = Date.now(); !atPrompt[pane] && setups[pane] && Date.now() - t0 < ms; ) await new Promise((r) => setTimeout(r, 50));
  };
  async function runSetup(pane: number) {
    Object.assign(setups[pane], { state: "run", code: undefined, at: Date.now() });
    await atPromptSoon(pane, 5000); // a shell without Gembala's markers never says so; typed ahead it still runs
    if (setups[pane]?.state !== "run") return;
    setups[pane].at = Date.now();
    atPrompt[pane] = false;
    ran[pane] = true;
    toShell(pane, setups[pane].cmd, true);
  }
  function setupDone(pane: number, code: number) {
    const s = setups[pane];
    if (s?.state !== "run") return;
    if (code === 0) endSetup(pane, true);
    else Object.assign(s, { state: "failed", code });
  }
  /// FR-50 for the running command; the shell stays
  async function stopSetup(pane: number) {
    if (setups[pane]?.state !== "run") return;
    setups[pane].state = "stopping";
    await call("pane.kill", { pane }).catch(() => {});
    await atPromptSoon(pane, 4000);
  }
  const skipSetup = async (pane: number) => (await stopSetup(pane), setups[pane] && endSetup(pane, true));
  const cancelSetup = async (pane: number) => (await stopSetup(pane), setups[pane] && (setups[pane].state = "canceled"));
  function removeSetup(pane: number) {
    const dir = setups[pane].dir;
    endSetup(pane, false);
    for (const [wi, w] of wss.entries()) for (const t of w.tabs) if (panes(t.tree).includes(pane)) return void removeWorktree(wi, t, dir);
  }
  /// FR-71: close the tab, then remove its worktree; uncommitted changes = a confirmation listing the files
  async function removeWorktree(wi: number, t: Tab, dir: string | undefined = meta[t.focus]?.git?.root) {
    if (!dir) return;
    const go = async (force: boolean) => {
      for (const p of withUnder(panes(t.tree))) await call("pane.close", { pane: p }).catch(() => {});
      await new Promise((r) => setTimeout(r, 500));
      const r = await call("git.worktree_remove", { dir, force }).catch((e) => ({ error: String(e?.message ?? e) }));
      if (r.error) return say(r.error === "pane_in_worktree" ? tt("err.pane_in_worktree") : tt("wt.removeFailed", { why: errText(r.error, r.args) }));
      // pen 107: the daemon's per-file status and line counts; an older daemon sends only the paths
      if (r.dirty) return void (wtDel = { wi, dir, files: r.files ?? r.dirty.map((path: string) => ({ path, st: "", add: null, del: null })) });
      say(tt("wt.removed", { dir: home(dir) }));
    };
    wtDel = null;
    await go(false);
    wtForce = () => go(true);
  }
  let wtDel = $state<{ wi: number; dir: string; files: { path: string; st: string; add: number | null; del: number | null }[] } | null>(null);
  let wtForce: () => void = () => {};
  // FR-13: role templates (pen screen 17): one pane per role in a new tab, the workspace brief goes into the launch hint
  // name/desc: tpl.<key>, tpl.<key>Desc; role label: tpl.role.<label key> + number; role id goes to the daemon as is;
  // pane names are addresses agents type (`gembala send worker-1`), so they stay English in both languages
  const TEMPLATES: { key: string; roles: [string, string, string, string][] }[] = [
    { key: "coord", roles: [["coord", "koordinator", "claude", "coord"], ["worker 1", "pekerja", "claude", "worker-1"], ["worker 2", "pekerja", "codex", "worker-2"], ["reviewer", "reviewer", "codex", "review"]] },
    { key: "plan", roles: [["planner", "planner", "claude", "plan"], ["worker", "pekerja", "claude", "worker"]] },
    { key: "pair", roles: [["reviewer 1", "reviewer", "claude", "review-1"], ["reviewer 2", "reviewer", "codex", "review-2"]] },
  ];
  const roleLabel = (l: string) => {
    const [k, n] = l.split(" ");
    return `${tt(`tpl.role.${k}` as Key)}${n ? ` ${n}` : ""}`;
  };
  const READONLY = ["koordinator", "planner", "reviewer"];
  let tpl = $state<{ wi: number; t: number; rows: { label: string; role: string; prof: number; name: string }[]; brief: string; task: string } | null>(null);
  /// FR-99 P4: "Brief workspace…" from the workspace menu: the brief alone, without opening a template
  let briefDlg = $state<{ wi: number; text: string } | null>(null);
  // FR-91 / FR-119 pen 93: hand this agent's work to another agent; the agent writes the summary itself (TECH 46.2)
  /// TECH 80: a limited agent can't write its summary, so the user edits one drafted from what the daemon holds
  type HandSum = { status: "partial" | "done" | "blocked"; goal: string; decisions: string; files: string; remaining: string; evidence: string; held: number };
  let handDlg = $state<{ pane: number; to: string; err?: string; limit?: HandSum; busy?: boolean; opened?: { profile: string; pane: number } } | null>(null);
  const handTargets = $derived(
    handDlg
      ? [
          ...rows.filter((r) => r.pane !== handDlg!.pane && r.agent !== "shell").map((r) => ({ to: r.name, label: labels[r.pane] || r.name, sub: agentName(meta[r.pane]?.profile), fresh: false })),
          ...(cfg?.values.profiles ?? []).filter((p) => p.agent !== "shell" && installed.includes(p.agent)).map((p) => ({ to: p.id, label: tt("hand.newOf", { name: p.name }), sub: tt("hand.opensNext"), fresh: true })),
        ]
      : [],
  );
  /// rows from the text itself (about 70 characters a line), so a long field shows without CSS field-sizing
  const rowsOf = (t: string) => Math.min(5, Math.max(1, t.split("\n").reduce((n, l) => n + Math.max(1, Math.ceil(l.length / 70)), 0)));
  async function limitHand(pane: number) {
    const b: any = await call("pane.limit_brief", { pane }).catch(() => null);
    handDlg = { pane, to: "", limit: { status: "partial", goal: b?.goal ?? "", decisions: b?.last ?? "", files: (b?.files ?? []).join("\n"), remaining: "", evidence: "", held: b?.held ?? meta[pane]?.limit?.queued ?? 0 } };
  }
  async function sendLimitHand() {
    const d = handDlg;
    const s = d?.limit;
    const pick = handTargets.find((x) => x.to === d?.to);
    if (!d || !s || !pick || d.busy) return;
    d.busy = true;
    d.err = undefined;
    const files = s.files.split("\n").map((x) => x.trim()).filter(Boolean).join(", ");
    const brief = `Status: ${s.status}\nGoal: ${s.goal}\nDecisions: ${s.decisions}\nFiles: ${files}\nRemaining: ${s.remaining}\nEvidence: ${s.evidence}`;
    let to: Record<string, unknown> = { to: pick.to };
    // a pane this dialog already opened for the same profile is used again when the first move was refused, so a
    // second Kirim never opens a second agent; only a gone one is replaced
    const again = d.opened?.profile === pick.to && !dead[d.opened.pane] && meta[d.opened.pane] ? d.opened.pane : null;
    if (again != null) to = { to_pane: again };
    else if (pick.fresh) {
      // "X baru": opened beside the limited pane, never a resume command typed into a shell; failing here moves nothing
      const w = wss.find((x) => x.tabs.some((y) => panes(y.tree).includes(d.pane)));
      const t = w?.tabs.find((x) => panes(x.tree).includes(d.pane));
      const id = w ? await createPane({ profile: pick.to, from_pane: d.pane, workspace: w.id }).catch(() => null) : null;
      if (id == null || !t) {
        d.busy = false;
        d.err = tt("hand.openFail");
        return;
      }
      t.tree = split(t.tree, d.pane, "row", id);
      d.opened = { profile: pick.to, pane: id };
      to = { to_pane: id };
    }
    const r: any = await call("pane.limit_move", { pane: d.pane, ...to, brief }).catch((e) => ({ error: String(e) }));
    d.busy = false;
    // refused (the target closed meanwhile, say): the dialog and what the user typed stay, the queue is untouched
    if (r?.error) d.err = errText(r.error);
    else {
      handDlg = null;
      syncHold(d.pane, null, meta[d.pane]?.loginStep ?? null);
    }
  }
  function sendHandoff() {
    const d = handDlg;
    if (!d?.to) return;
    if (d.limit) return void sendLimitHand();
    call("pane.handoff", { pane: d.pane, to: d.to }).then(
      () => (handDlg = null),
      (e) => handDlg && (handDlg.err = errText(String(e))),
    );
  }
  function saveBrief() {
    if (!briefDlg) return;
    wss[briefDlg.wi].brief = briefDlg.text.trim().slice(0, 4000) || undefined;
    briefDlg = null;
  }
  function pickTemplate(t: number) {
    if (!tpl) return;
    const prefer = (agent: string) => Math.max(0, startProfiles.findIndex((p) => p.agent === agent));
    tpl.t = t;
    tpl.rows = TEMPLATES[t].roles.map(([label, role, agent, name]) => ({ label, role, prof: prefer(agent), name }));
  }
  function openTemplate(wi = at.ws, task = "") {
    if (!startProfiles.length) return say(tt("main.noAgents"));
    tpl = { wi, t: 0, rows: [], brief: wss[wi]?.brief ?? "", task };
    pickTemplate(0);
  }
  const limitOf = (role: string, prof: number) =>
    !READONLY.includes(role) ? "edit" : startProfiles[prof]?.agent === "claude" ? "lock" : "warn";
  async function runTemplate() {
    if (!tpl) return;
    const { wi, rows, task } = tpl;
    const title = tt(`tpl.${TEMPLATES[tpl.t].key}` as Key);
    const w = wss[wi];
    w.brief = tpl.brief.trim().slice(0, 4000) || undefined;
    const from = wi === at.ws ? tab?.focus : undefined;
    tpl = null;
    const ids: number[] = [];
    for (const r of rows) {
      const p = startProfiles[r.prof];
      if (!p) continue;
      const id = await createPane({ profile: p.id, account: p.account, workspace: w.id, from_pane: from, cwd: from === undefined ? w.root : undefined, role: r.role });
      ids.push(id);
      if (r.name.trim()) call("pane.rename", { pane: id, name: r.name.trim().toLowerCase() }).then((x) => renamed(id, x)).catch(() => {});
    }
    if (!ids.length) return;
    // 2 = left|right, 3 = left | right top/bottom, 4 = 2x2 grid
    let tree: Node = { pane: ids[0] };
    if (ids[1] !== undefined) tree = split(tree, ids[0], "row", ids[1]);
    if (ids[2] !== undefined) tree = split(tree, ids.length > 3 ? ids[0] : ids[1], "col", ids[2]);
    if (ids[3] !== undefined) tree = split(tree, ids[1], "col", ids[3]);
    w.tabs.push({ id: uid(), title, tree, focus: ids[0] });
    at = { ws: wi, tab: w.tabs.length - 1 };
    zoomed = false;
    // FR-99 P4: the task goes to the first role through the message engine (not typed into the pane), once the agents have had time to start
    if (task.trim()) setTimeout(() => sendMsg(ids[0], task.trim(), false).then((e) => e && say(e)), 5000);
  }
  /// structured panes are opt-in (Settings)
  const structuredOn = (agent: string) => (agent === "agy" ? cfg?.values.ui.agy_structured : agent === "omp" ? cfg?.values.ui.omp_structured : cfg?.values.ui.cc_structured) === true;
  /// the shell pane is replaced by a profile pane in the same spot (agent runs with official hooks, FR-4);
  /// `under` keeps the shell hidden behind the new pane instead (it comes back when the agent exits)
  async function swapToProfile(old: number, profile: string, account?: string, pick = false, { under = false, ...extra }: Record<string, unknown> = {}): Promise<number | undefined> {
    const m = meta[old];
    if (!m) return;
    const id = await createPane({ profile, cwd: m.cwd ?? undefined, workspace: wsIdOf(old), account, pick, ...(under ? { under: old } : {}), ...extra });
    rememberAgent(wsIdOf(old), profile);
    for (const w of wss)
      for (const t of w.tabs)
        if (panes(t.tree).includes(old)) {
          t.tree = replace(t.tree, old, id);
          if (t.focus === old) t.focus = id;
        }
    // FR-107: the structured pane sits on top; the shell keeps its PTY and scrollback behind it
    if (under || extra.kind === "commandcode") {
      meta[id].under = old;
      return id;
    }
    delete meta[old];
    call("pane.close", { pane: old }).catch(() => {}); // its pane.exit doesn't find the tab anymore: ignored
    return id;
  }
  /// FR-107: a structured pane's hidden shell goes with it when a tab or workspace closes (it isn't in the tree)
  const withUnder = (ids: number[]) => ids.flatMap((p) => (meta[p]?.under !== undefined ? [meta[p].under!, p] : [p]));

  /// FR-99 P1: a sentence typed into the terminal by mistake. zsh answers 127 (command not found); three words or more,
  /// so a mistyped short command (`gti status`) doesn't get the offer. Shown in Simple and Full (user decision 10 Nov 2026).
  let offer = $state<Record<number, string>>({});
  let offerAt = $state<Record<number, number>>({});
  /// FR-100: the report dialog (the user's own, or an agent's draft from `gembala report`)
  let reportDraft = $state<{ title: string; body: string; from?: string; id?: string } | null>(null);
  const reportsFor = (pane: number) => (msgData?.reports ?? []).filter((r: any) => r.from_pane === pane);
  /// FR-99 P2: every card a pane holds, oldest first (frontCard picks the front one). A draft or the command offer has no
  /// timestamp of its own, so it counts as the oldest: it needs a person too.
  type Card = { id: string; kind: "message" | "open" | "report" | "offer" | "limit" | "login"; at: number; m?: any; o?: any; r?: any };
  /// FR-93 / FR-32: the daemon's view of a held or logged-out pane, from `pane.info` and the `pane.limit`/`pane.login` events
  function syncHold(pane: number, limit: any, login: string | null) {
    const m = meta[pane];
    if (!m) return;
    if (JSON.stringify(m.limit ?? null) !== JSON.stringify(limit)) {
      if (limit && !m.limit) m.limitAt = Date.now();
      m.limit = limit;
    }
    if ((m.loginStep ?? null) !== login) m.loginStep = login;
  }
  /// "bisa lagi 14.30" from the reset the agent reported (epoch seconds); none = the hold's own 5-hour cap
  const resetClock = (at: number | null) => (at ? new Date(at * 1000).toLocaleTimeString(i18n.lang === "en" ? "en-GB" : "id-ID", { hour: "2-digit", minute: "2-digit" }).replace(":", i18n.lang === "en" ? ":" : ".") : "");
  async function limitAct(pane: number, act: "retry" | "reset") {
    const r =
      act === "retry"
        ? await call("pane.limit_retry", { pane }).catch((e) => ({ error: String(e) }))
        : await call("pane.limit_at_reset", { pane, on: !meta[pane]?.limit?.at_reset }).catch((e) => ({ error: String(e) }));
    if (r?.error) say(errText(r.error));
    else if (act === "reset") syncHold(pane, r, meta[pane]?.loginStep ?? null);
    else syncHold(pane, null, meta[pane]?.loginStep ?? null);
  }
  function cardsFor(pane: number): Card[] {
    const cards: Card[] = [
      ...pendingFor(pane).map((m: any) => ({ id: `msg:${m.id}`, kind: "message" as const, at: (m.at ?? 0) * 1000, m })),
      ...opensFor(pane).map((o: any) => ({ id: `open:${o.id}`, kind: "open" as const, at: (o.at ?? 0) * 1000, o })),
      ...reportsFor(pane).map((r: any) => ({ id: `rep:${r.id}`, kind: "report" as const, at: (r.at ?? now / 1000) * 1000, r })),
    ];
    if (offer[pane]) cards.push({ id: "offer", kind: "offer", at: offerAt[pane] ?? now });
    // FR-93 / FR-32: the agent's own hook said so; the card carries the choices (mockup-fr93-fr32-fr94.html)
    if (meta[pane]?.limit) cards.push({ id: "limit", kind: "limit", at: meta[pane].limitAt ?? now });
    if (meta[pane]?.loginStep) cards.push({ id: "login", kind: "login", at: now });
    return cards;
  }
  /// a pane name from the message engine ("shell-11") as a person reads it: "OpenCode · Migrasi API"
  function whoOf(name: string) {
    const p = Object.keys(meta).map(Number).find((x) => meta[x]?.name === name);
    if (p == null) return name;
    return [agentName(meta[p]?.profile), labels[p]].filter(Boolean).join(" · ") || name;
  }
  /// fills `installed` when the app opens; "Check again" on an open card forces a new look. No rows = detection ran out of
  /// time (a busy Mac), so it's asked again by itself
  const findInstalled = (refresh = false) =>
    call("agents.detect", { refresh }).then((a: Agent[]) => {
      if (a.length) installed = a.filter((x) => x.installed).map((x) => x.agent);
      else setTimeout(findInstalled, 10_000);
    }).catch(() => {});
  /// FR-75: an agent that isn't installed is never offered ("Buka dan kirim"), only refused (mockup section 3)
  const installedAgent = (profile: string) => {
    const agent = cfg?.values.profiles.find((p) => p.id === profile)?.agent ?? "";
    return installed.includes(agent);
  };
  /// one folded card, in a sentence: who wants what, with the message cut short
  function peekText(c: Card) {
    if (c.kind === "message")
      return simple
        ? tt("card.peekMsg", { from: whoOf(c.m.from), to: whoOf(c.m.to), text: shortPreview(c.m.preview) })
        : tt("card.peekMsgFull", { from: c.m.from, to: c.m.to, text: shortPreview(c.m.preview) });
    if (c.kind === "open") return tt("card.peekOpen", { from: simple ? whoOf(c.o.from) : c.o.from, who: openWho(c.o), text: shortPreview(c.o.body) });
    if (c.kind === "report") return tt("card.peekReport", { from: c.r.from, title: c.r.title });
    return tt("offer.peek");
  }
  const shortPreview = (s: string) => (s.length > 70 ? `${s.slice(0, 69)}…` : s);
  // a word starting with "-" is a flag: a command that wasn't found (`claude-kantor --permission-mode default`), not a sentence
  const askOffer = (cmd: string, code: number) => code === 127 && cmd.trim().split(/\s+/).length >= 3 && !/(^|\s)-/.test(cmd);
  /// the agent last started in this workspace (profile id), kept in localStorage like the other view preferences
  const LAST_AGENT = "gembala.lastAgent";
  let lastAgent = $state<Record<string, string>>((() => { try { return JSON.parse(localStorage.getItem(LAST_AGENT) ?? "{}"); } catch { return {}; } })());
  function rememberAgent(wsId: string | undefined, profile?: string) {
    if (!wsId || !profile || (cfg?.values.profiles.find((p) => p.id === profile)?.agent ?? "shell") === "shell") return;
    lastAgent[wsId] = profile;
    try { localStorage.setItem(LAST_AGENT, JSON.stringify(lastAgent)); } catch {}
  }
  /// the agent offered for a sentence that went to zsh: the one last started in this workspace, else the first installed
  const offerAgent = $derived.by(() => {
    const list = (cfg?.values.profiles ?? []).filter((p) => p.agent !== "shell" && installed.includes(p.agent));
    return list.find((p) => p.id === lastAgent[ws?.id ?? ""]) ?? list[0];
  });
  /// "Kirim": this terminal pane becomes the agent and the sentence is its first message (same wait as a manual task)
  async function sendOffer(pane: number) {
    const text = offer[pane];
    dismissOffer(pane);
    if (!offerAgent) return void (welcome = await call("agents.detect", {}).catch(() => []));
    const id = await swapToProfile(pane, offerAgent.id);
    if (id !== undefined) await firstMessage(id, text);
  }
  function setOffer(pane: number, cmd: string, code: number) {
    const text = askOffer(cmd, code) ? cmd.trim() : "";
    if (!text) return dismissOffer(pane);
    offer[pane] = text;
    offerAt[pane] = Date.now();
  }
  function dismissOffer(pane: number) {
    delete offer[pane];
    delete offerAt[pane];
  }
  /// the daemon only accepts a send once the agent's status is idle (hook or prompt on screen), so retry while it says
  /// busy/blocked (starting, trust dialog) instead of waiting a fixed time; 30 s later the text goes to the input box
  async function firstMessage(id: number, task: string) {
    const until = Date.now() + 30_000;
    while (Date.now() < until) {
      // `call` rejects with the error code
      const err = await call("msg.send", { to: id, body: task }).then(() => "", (e) => String(e?.message ?? e));
      if (!err) return;
      if (err !== "target_busy" && err !== "target_blocked") break;
      await new Promise((res) => setTimeout(res, 500));
    }
    rich = { pane: id, text: task };
  }
  /// FR-101 (5): what the "⋯" of a narrow pane bar offers (the chips the width hid, and the rest)
  function barMenu(pane: number, g: any): MItem[] {
    const m: MItem[] = [[tt("chip.attach"), async () => attach(pane, await invoke<string[]>("pick_files"), true)]];
    if (g?.repo && g.files) m.push([`${tt("chip.diffTip", { key: combo("pane.diff.toggle") })} · ${g.files}`, () => openChanges(pane)]);
    m.push([`${tt("toolbar.chip.rich_input")} ${combo("pane.input.rich")}`, () => openRich(pane)]);
    m.push([tt("folder.toggle"), () => toggleFolder(pane)]);
    if (meta[pane]?.cwd) m.push([`${tt("chip.copyCwd")} · ${short(meta[pane].cwd)}`, () => copy(meta[pane]?.cwd ?? "")]);
    if (g?.repo && g.branch) m.push([`${tt("chip.branch")} ${g.branch}`, () => copy(g.branch)]);
    m.push([tt("set.title"), () => (settingsOpen = true)]);
    return m;
  }

  async function startInFolder(pane: number) {
    const path = await invoke<string | null>("pick_folder").catch(() => null);
    if (path) toShell(pane, `cd ${quote(path)}`, true);
  }

  /// FR-99 P1: "Buka Claude Code" on the welcome card = the Start panel's pane becomes that agent, or a new tab
  async function openAgent(agent: string) {
    const p = (cfg?.values.profiles ?? []).find((x) => x.agent === agent);
    if (!p) return;
    welcome = null;
    if (startHere !== null) await swapToProfile(startHere, p.id);
    else await newTab(p.id);
  }
  /// official install guide per agent (opened through the SEC-14 link check like any link)
  const GUIDE: Record<string, string> = {
    claude: "https://code.claude.com/docs/en/overview",
    codex: "https://github.com/openai/codex",
    omp: "https://github.com/can1357/oh-my-pi",
    opencode: "https://opencode.ai/docs",
    commandcode: "https://commandcode.ai/docs",
    gemini: "https://github.com/google-gemini/gemini-cli",
    agy: "https://antigravity.google/docs/cli/reference",
  };
  let installing = $state(false);
  async function redetect() {
    welcome = await call("agents.detect", {}).catch(() => welcome);
    if (welcome?.some((a) => a.installed)) installing = false;
  }
  /// FR-99 P1: a terminal tab "Pasang <agent>" with the install command typed but not run: the user reads it and presses Enter.
  /// Detection runs again every 5 s while the welcome card waits (ponytail: polling; hook it to the block's exit if it gets in the way).
  async function installInTerminal(a: Pick<Agent, "name" | "install">) {
    const id = await newTab();
    const t = ws?.tabs.find((x) => panes(x.tree).includes(id));
    if (t) t.title = tt("wel.installTab", { name: a.name });
    if (editorShown(id)) draft[id] = a.install;
    else toShell(id, a.install, false);
    if (installing) return;
    installing = true;
    const until = Date.now() + 10 * 60_000;
    while (installing && welcome && Date.now() < until) {
      await new Promise((r) => setTimeout(r, 5000));
      await redetect();
    }
    installing = false;
  }

  /// FR-125 (TECH 69.10): the same on a host. The command is typed, not run: Enter stays with the user
  async function installOnHost(host: string, a: Pick<Agent, "name" | "install">) {
    settingsOpen = false;
    let wi = wss.findIndex((w) => w.host === host);
    if (wi < 0) {
      wss.push({ id: uid(), name: labelOf(host), root: "~", tabs: [], color: nextColor(wss), host });
      wi = wss.length - 1;
    }
    const id = await newTab(undefined, wi);
    const t = wss[wi].tabs.find((x) => panes(x.tree).includes(id));
    if (t) t.title = tt("wel.installTab", { name: a.name });
    if (editorShown(id)) draft[id] = a.install;
    else toShell(id, a.install, false);
  }

  /// FR-59: attachments in the editor = quoted paths inserted into the text (+ button, file drag, ⌘V image)
  function insertPaths(pane: number, paths: string[]) {
    if (!paths.length) return;
    const d = draft[pane] ?? "";
    draft[pane] = d + (d && !d.endsWith(" ") ? " " : "") + paths.map(quote).join(" ") + " ";
    document.querySelector<HTMLTextAreaElement>(`[data-editor="${pane}"]`)?.focus();
  }
  const IMG: Record<string, string> = { "image/png": "png", "image/jpeg": "jpg", "image/gif": "gif", "image/webp": "webp" };
  /// ⌘V image in the editor: saved to Gembala's temp folder (SEC-34), then its path inserted, like in the terminal (FR-54)
  async function pasteToEditor(pane: number, e: ClipboardEvent, add = (path: string) => insertPaths(pane, [path])) {
    const item = [...(e.clipboardData?.items ?? [])].find((i) => i.kind === "file" && IMG[i.type]);
    const file = item?.getAsFile();
    if (!item || !file) return; // plain text: the textarea handles it
    e.preventDefault();
    const path = await invoke<string>("save_paste", { data: b64(new Uint8Array(await file.arrayBuffer())), ext: IMG[item.type] }).catch(() => "");
    if (!path) return say(tt("main.imageFailed"));
    if (meta[pane]) meta[pane].pastes = [...(meta[pane].pastes ?? []), path];
    add(path);
  }

  /// Tab/Esc: text moves to the zsh line, control goes to the terminal (zsh autocomplete still works)
  function handOff(pane: number, tab: boolean) {
    toShell(pane, draft[pane] ?? "", false);
    if (tab) call("pane.write", { pane, data: b64(new Uint8Array([9])) });
    draft[pane] = "";
    atPrompt[pane] = false;
    tiles[pane]?.focus();
  }
  // FR-59 Warp-style autocomplete: gray suggestion from history (→ accepts), Tab = folder/file/command list
  let zhist: string[] = []; // zsh history, loaded once when the app opens
  let homePath = $state("");
  type Comp = { label: string; kind: string; insert: string };
  // `auto` = account suggestions that show up on their own while typing `cl…` (FR-61): Tab/Enter fills the command, then
  // arguments can be added before the next Enter runs it
  let comp = $state<{ pane: number; items: Comp[]; sel: number; auto?: boolean } | null>(null);
  /// FR-59: folder picker from the folder chip (Warp-style): search, "..", subfolders; Enter = `cd` in the pane
  let dirs = $state<{ pane: number; dir: string; all: string[]; q: string; sel: number } | null>(null);
  const dirItems = $derived.by(() => {
    if (!dirs) return [];
    const q = dirs.q.toLowerCase();
    // FR-119 pen 80: going up sits last, under the matches
    return [...dirs.all.filter((n) => n.toLowerCase().includes(q)), ...(q ? [] : [".."])];
  });
  async function openDirs(pane: number) {
    const dir = meta[pane]?.cwd ?? homePath;
    dirs = { pane, dir, all: await subdirs(dir, ""), q: "", sel: 0 };
  }
  const subdirs = async (dir: string, prefix: string) =>
    (await invoke<[string, boolean][]>("list_dir", { dir, prefix }).catch(() => [] as [string, boolean][])).filter(([, d]) => d).map(([n]) => n);
  async function dirsInput() {
    if (!dirs) return;
    dirs.sel = 0;
    // hidden folders are only searched when the search starts with a dot (like Tab in the editor)
    if (dirs.q.startsWith(".") || dirs.all.some((n) => n.startsWith("."))) dirs.all = await subdirs(dirs.dir, dirs.q.startsWith(".") ? "." : "");
  }
  function cdTo(name: string | undefined) {
    if (!dirs || !name) return;
    const { pane, dir } = dirs;
    dirs = null;
    draft[pane] = name === ".." ? "cd .." : `cd ${quote(`${dir}/${name}`)}`;
    runDraft(pane);
  }
  /// pen 80: "Choose from Finder" = the native folder dialog, then the same `cd` as a picked row
  async function cdFinder() {
    if (!dirs) return;
    const { pane } = dirs;
    dirs = null;
    const path = await invoke<string | null>("pick_folder").catch(() => null);
    if (!path) return;
    draft[pane] = `cd ${quote(path)}`;
    runDraft(pane);
  }
  function dirsKey(e: KeyboardEvent) {
    if (!dirs) return;
    const n = dirItems.length;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      dirs.sel = (dirs.sel + (e.key === "ArrowDown" ? 1 : n - 1)) % Math.max(1, n);
      tick().then(() => document.querySelector(".dirs .opt.on")?.scrollIntoView({ block: "nearest" }));
    } else if (e.key === "Enter") (e.preventDefault(), cdTo(dirItems[dirs.sel]));
    else if (e.key === "Backspace" && !dirs.q) (e.preventDefault(), cdTo("..")); // pen 80: ⌫ on an empty search goes up
    else if (e.key === "Escape") (e.preventDefault(), (dirs = null));
  }
  /// FR-61 variant C: `cl…` in the input = one suggestion per Claude account; first selected = the workspace default account
  async function accountSuggest(pane: number) {
    const r = await call("account.list", {}).catch(() => null);
    const rows: { account: { id: string; name: string; agent: string }; status: { email?: string } }[] = r?.accounts ?? [];
    const items = rows
      .filter((x) => x.account.agent === "claude")
      // FR-61: Utama = `claude-utama`, not plain `claude`: the pane shell follows the workspace default account (CLAUDE_CONFIG_DIR),
      // so `claude` there runs as that account even if the user picked Utama
      .map((x) => ({ label: `claude · ${x.account.name}`, kind: x.status.email ?? "", insert: `claude-${x.account.id} ` }));
    const d = draft[pane] ?? "";
    if (items.length < 2 || d.length < 2 || !"claude".startsWith(d)) return;
    // this pane's session that just finished (FR-56) = first row and selected, so Enter doesn't override the intent to resume
    const resume = meta[pane]?.ended?.resume;
    if (resume?.startsWith("claude")) return void (comp = { pane, items: [{ label: resume.replace(/([0-9a-f]{8})-[0-9a-f-]{27}$/, "$1…"), kind: tt("comp.lastSession"), insert: `${resume} ` }, ...items], sel: 0, auto: true });
    const def = wss.find((w) => w.id === wsIdOf(pane))?.accounts?.claude;
    comp = { pane, items, sel: Math.max(0, items.findIndex((it) => it.insert === `claude-${def} `)), auto: true };
  }
  const ghost = (pane: number) => suggestion(draft[pane] ?? "", meta[pane]?.ended?.resume, history, zhist);
  async function complete(pane: number) {
    const text = draft[pane] ?? "";
    const token = /(\S*)$/.exec(text)![1];
    const before = text.slice(0, text.length - token.length);
    let items: Comp[];
    const cwd = meta[pane]?.cwd ?? homePath;
    const pick = (names: string[], kind: string) =>
      names.filter((n) => n.startsWith(token)).map((n) => ({ label: n, kind, insert: `${before}${n} ` }));
    if (/^\s*git\s+(checkout|switch|merge|rebase|diff|log|branch\s+-[dD]|push\s+\S+|pull\s+\S+)\s+$/.test(before)) {
      items = pick(await invoke<string[]>("git_branches", { dir: cwd }).catch(() => [] as string[]), "Branch");
    } else if (/^\s*(npm|pnpm|yarn|bun)\s+run\s+$/.test(before)) {
      items = pick(await invoke<string[]>("npm_scripts", { dir: cwd }).catch(() => [] as string[]), "Script");
    } else if (!before.trim() && !token.includes("/")) {
      const cmds = await invoke<string[]>("list_commands", { prefix: token }).catch(() => [] as string[]);
      items = cmds.map((c) => ({ label: c, kind: "Perintah", insert: `${before}${c} ` }));
    } else {
      const tok = token.replace(/^~(?=\/|$)/, homePath);
      const cut = tok.lastIndexOf("/") + 1;
      const [dirPart, prefix] = [tok.slice(0, cut), tok.slice(cut)];
      const dir = dirPart.startsWith("/") ? dirPart : `${cwd}/${dirPart}`;
      const onlyDirs = before.trim() === "cd";
      const entries = await invoke<[string, boolean][]>("list_dir", { dir, prefix }).catch(() => [] as [string, boolean][]);
      const keep = token.slice(0, token.length - prefix.length);
      items = entries
        .filter(([, isDir]) => isDir || !onlyDirs)
        .map(([n, isDir]) => ({ label: n + (isDir ? "/" : ""), kind: isDir ? "Folder" : "File", insert: before + keep + n.replace(/ /g, "\\ ") + (isDir ? "/" : " ") }));
    }
    if (!items.length) return;
    if (items.length === 1) return void ((draft[pane] = items[0].insert), (comp = null));
    comp = { pane, items, sel: 0 };
  }

  function editorKey(pane: number, e: KeyboardEvent) {
    const ta = e.currentTarget as HTMLTextAreaElement;
    editorErr[pane] = "";
    // autocomplete list open: ↑↓ moves, Tab/Enter picks, Esc closes, any other key = list closed
    if (comp?.pane === pane) {
      const n = comp.items.length;
      if (["ArrowDown", "ArrowUp", "Tab", "Enter", "Escape"].includes(e.key)) e.preventDefault();
      if (e.key === "ArrowDown") return void (comp.sel = (comp.sel + 1) % n);
      if (e.key === "ArrowUp") return void (comp.sel = (comp.sel + n - 1) % n);
      if (e.key === "Tab" || e.key === "Enter") return void ((draft[pane] = comp.items[comp.sel].insert), (comp = null));
      if (e.key === "Escape") return void (comp = null);
      // account suggestions stay open while the text still starts with `claude` (handled by onEditorInput)
      if (!comp.auto) comp = null;
    }
    // gray suggestion: → at the end of the text = accept
    if (e.key === "ArrowRight" && ta.selectionStart === ta.value.length && ghost(pane)) {
      e.preventDefault();
      draft[pane] = (draft[pane] ?? "") + ghost(pane);
      comp = null; // the text no longer starts with `claude`: account suggestions close so Enter runs this text
      return;
    }
    // @ list open: Tab/Enter picks, arrows move, Esc closes
    if (mention?.editor && mention.pane === pane && mentionItems.length && ["Tab", "Enter", "ArrowUp", "ArrowDown", "Escape"].includes(e.key)) {
      e.preventDefault();
      if (e.key === "Tab" || e.key === "Enter") chooseMention(mention.sel);
      else onMentionKey(pane, e.key);
      return;
    }
    if (e.key === "Enter" && !e.shiftKey && !e.altKey) return void (e.preventDefault(), runDraft(pane));
    // Tab = autocomplete in the editor (`@…` text belongs to the agent hand-off, not completed)
    if (e.key === "Tab" && !e.shiftKey) return void (e.preventDefault(), !ta.value.startsWith("@") && complete(pane));
    if (e.key === "Escape") return void (e.preventDefault(), handOff(pane, false));
    if (e.key === "c" && e.ctrlKey) return void (e.preventDefault(), (draft[pane] = ""));
    const first = !ta.value.slice(0, ta.selectionStart).includes("\n");
    const last = !ta.value.slice(ta.selectionEnd).includes("\n");
    // ↑↓ = app session history (newest), then the user's zsh history; hi 0 = newest
    const h = [...history].reverse().concat(zhist);
    if (e.key === "ArrowUp" && first && h.length) {
      e.preventDefault();
      hi = Math.min(h.length - 1, hi + 1);
      draft[pane] = h[hi];
    } else if (e.key === "ArrowDown" && last && hi >= 0) {
      e.preventDefault();
      hi -= 1;
      draft[pane] = hi < 0 ? "" : h[hi];
    }
  }

  // FR-59: a focused pane with the editor shown = cursor to the editor
  $effect(() => {
    const f = tab?.focus;
    if (f !== undefined && editorShown(f)) setTimeout(() => document.querySelector<HTMLTextAreaElement>(`[data-editor="${f}"]`)?.focus(), 0);
  });

  // jalur1 item 1: a focused textarea (editor or xterm's helper) costs ~2.6 CPU points while idle, so after 20 s without
  // input the editor or terminal loses focus; the next key gives it back to the same element (RE-G: 3.4% -> 0.8% CPU,
  // 26 panes). Other fields (dialogs, settings) keep their focus.
  $effect(() => {
    let t: ReturnType<typeof setTimeout>;
    let dropped: HTMLTextAreaElement | null = null;
    const arm = () => {
      clearTimeout(t);
      t = setTimeout(() => {
        const e = document.activeElement;
        if (e instanceof HTMLTextAreaElement && (e.dataset.editor || e.classList.contains("xterm-helper-textarea"))) {
          dropped = e;
          e.blur();
        }
      }, 20_000);
    };
    const key = () => {
      if (dropped?.isConnected && document.activeElement === document.body) dropped.focus();
      dropped = null;
      arm();
    };
    window.addEventListener("keydown", key, true);
    window.addEventListener("pointerdown", arm, true);
    arm();
    return () => {
      clearTimeout(t);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("pointerdown", arm, true);
    };
  });

  // FR-57: `@` at the start of a pane prompt = list of other agents; picking one = send bar in that pane
  // editor = the list is triggered from the input editor (FR-59), not from typing in the terminal
  // picked = names already completed from this `@@` list (pick several agents at once)
  let mention = $state<{ pane: number; q: string; sel: number; editor?: boolean; inline?: boolean; picked?: string[] } | null>(null);
  let lempar = $state<{ pane: number; to: number; name: string; body: string; error: string } | null>(null);
  const mentionItems = $derived(
    mention
      ? targets.filter(
          (r) => !mention!.picked?.includes(r.name) && [r.name, r.agent, meta[r.pane]?.busy ?? ""].some((s) => s.toLowerCase().startsWith(mention!.q.toLowerCase())),
        )
      : [],
  );
  /// FR-119 pen 75: "open a new pane" rows at an agent prompt = names `gembala send` opens through a card (daemon `can_open`:
  /// profiles, plus `<agent>-utama` / `<agent>-<id>` per account); only installed agents; the agent writes the name, the daemon asks
  const openItems = $derived.by(() => {
    if (!mention?.inline) return [];
    const q = mention.q.toLowerCase();
    const accts = cfg?.values.accounts ?? [];
    const rows: { name: string; agent: string; label: string; sub: string }[] = [];
    for (const p of cfg?.values.profiles ?? []) {
      if (p.agent === "shell" || (installed.length && !installed.includes(p.agent))) continue;
      const mine = accts.filter((a) => a.agent === p.agent);
      if (!mine.length) rows.push({ name: p.id, agent: p.agent, label: p.name, sub: "" });
      else
        for (const a of [{ id: "utama", name: tt("acc.main") }, ...mine])
          if (!rows.some((r) => r.name === `${p.agent}-${a.id}`)) rows.push({ name: `${p.agent}-${a.id}`, agent: p.agent, label: p.name, sub: tt("men.acct", { name: a.name }) });
    }
    return rows.filter((r) => !mention!.picked?.includes(r.name) && r.name.toLowerCase().startsWith(q));
  });
  /// In the terminal the trigger is `@@` (a single `@` belongs to the agent: file picker in Claude/OMP). `@@` at line start = send bar;
  /// mid-sentence (e.g. "check for @@om") = replaced by `@<pane name>` for that agent
  function onLine(pane: number, line: string) {
    const m = /(?:^|\s)@@([\w.-]*)$/.exec(line);
    // always complete the name: Gembala can't be sure of the TUI prompt line content, so "line start" can't be relied on
    mention = m ? { pane, q: m[1], sel: 0, inline: true } : null;
  }
  function onMentionKey(pane: number, key: string): boolean {
    const n = mentionItems.length + openItems.length;
    if (!mention || mention.pane !== pane || !n) return false;
    // FR-118: only before the first pick; after it the `@@…` is already replaced, so there is nothing to erase
    if (key === "Alt+Enter") return mention.inline && !mention.picked ? (chooseMention(mention.sel, true), true) : false;
    if (key === "ArrowDown") mention.sel = (mention.sel + 1) % n;
    else if (key === "ArrowUp") mention.sel = (mention.sel + n - 1) % n;
    else if (key === "Tab" || key === "Enter") chooseMention(mention.sel);
    else mention = null; // Escape: close the list, the typed `@…` stays in the prompt
    return true;
  }
  function onEditorInput(pane: number) {
    const m = /^@([\w.-]*)$/.exec(draft[pane] ?? "");
    mention = m ? { pane, q: m[1], sel: 0, editor: true } : mention?.editor ? null : mention;
    const d = draft[pane] ?? "";
    const claudeAccts = (cfg?.values.accounts ?? []).some((a) => a.agent === "claude");
    if (claudeAccts && d.length >= 2 && "claude".startsWith(d)) {
      if (!(comp?.pane === pane && comp.auto)) accountSuggest(pane);
    } else if (comp?.pane === pane && comp.auto) comp = null;
  }
  function chooseMention(i: number, bar = false) {
    const r = mentionItems[i];
    const name = r?.name ?? openItems[i - mentionItems.length]?.name;
    if (!mention || !name) return;
    const { pane, q } = mention;
    if (mention.editor) {
      // in the editor: name completed, message written in the same box, Enter sends
      draft[pane] = `@${name} `;
      mention = null;
      return;
    }
    if (mention.inline && !bar) {
      // mid-sentence in an agent prompt: `@…` replaced by the full pane name; the agent uses `gembala send` (FR-9 hint)
      // `@@q` → `@name ` (one `@` left); the next pick from the same list = `@name2 ` after it
      const picked = mention.picked ?? [];
      // OpenCode opens its own mention menu on `@` and keeps it open, so the next Enter picks `@general` (9 Nov): both `@`
      // go and the bare name is written (the hint tells agents `shell-N` names are Gembala panes)
      const at = (meta[pane]?.busy ?? meta[pane]?.agent) === "opencode" ? "" : "@";
      const cut = q.length + (at ? 1 : 2);
      const text = picked.length ? `${at}${name} ` : "\x7f".repeat(cut) + name + " ";
      call("pane.write", { pane, data: b64(new TextEncoder().encode(text)) });
      // the tracked line changes too, so the next @@ list reads the right text
      tiles[pane]?.setLine((l) => (picked.length ? l + text : l.slice(0, -cut) + `${name} `));
      // the list stays open without the ones already picked: Tab/Enter adds an agent, Esc or keep typing = close
      const next = [...picked, name];
      mention = targets.some((t) => !next.includes(t.name)) ? { pane, q: "", sel: 0, inline: true, picked: next } : null;
      return;
    }
    if (!r) return;
    // `@@…` already sent to the TUI is deleted again with backspace
    call("pane.write", { pane, data: b64(new TextEncoder().encode("\x7f".repeat(q.length + 2))) });
    tiles[pane]?.resetLine();
    mention = null;
    lempar = { pane, to: r.pane, name: r.name, body: "", error: "" };
  }
  async function sendLempar(force = false) {
    if (!lempar?.body.trim()) return;
    const { pane, to, body } = lempar;
    const error = await sendMsg(to, body, force);
    if (error) return void (lempar && (lempar.error = error));
    lempar = null;
    tiles[pane]?.focus();
  }

  // FR-117: "system" is resolved here, so the light tokens exist in one CSS block only
  const lightMedia = matchMedia("(prefers-color-scheme: light)");
  let systemLight = $state(lightMedia.matches);
  $effect(() => {
    const change = () => (systemLight = lightMedia.matches);
    lightMedia.addEventListener("change", change);
    return () => lightMedia.removeEventListener("change", change);
  });
  $effect.pre(() => {
    document.documentElement.dataset.theme = ui.theme === "system" ? (systemLight ? "light" : "dark") : ui.theme;
  });
  // TECH 20: [ui] language; "system" uses the macOS list from Rust (WKWebView reports a single language)
  let sysLangs = $state<string[]>([...navigator.languages]);
  invoke<string[]>("system_lang").then((l) => void (l?.length && (sysLangs = l)), () => {});
  $effect(() => {
    i18n.lang = resolveLang(ui.language ?? "system", sysLangs);
    document.documentElement.lang = i18n.lang;
  });
  const tiles: Record<number, Tile> = $state({});
  let error = $state("");
  let box = $state<HTMLDivElement>();

  const uid = () => Math.random().toString(36).slice(2, 10);
  const base = (p: string | null | undefined) => (p ? p.split("/").filter(Boolean).at(-1) ?? "/" : "");
  const home = (p: string | null | undefined) => (p ?? "").replace(/^\/Users\/[^/]+/, "~");
  /// pane head and bottom bar: last two folders only (`~/…/gembala/app`, Gembala.pen 02); full path in the tooltip
  const short = (p: string | null | undefined) => {
    const a = home(p).split("/");
    return a.length > 4 ? [a[0], "…", ...a.slice(-2)].join("/") : a.join("/");
  };
  /// FR-52 tab subtitle: only what differs from the workspace. Folder = workspace root → empty; otherwise just the folder name
  /// (Gembala.pen 02: `main · requirements`); full path in the tooltip
  const where = (cwd: string | null | undefined, root: string) => {
    const c = home(cwd);
    return !c || c === root ? "" : base(c);
  };
  /// FR-52: default title = agent running in the focused pane, then the folder (`~` for home)
  /// FR-99 P5: the tab that holds a pane, by the name the sidebar shows
  const tabNameOf = (pane: number) => {
    const t = wss.flatMap((w) => w.tabs).find((x) => panes(x.tree).includes(pane));
    return t ? title(t) : "";
  };
  const title = (t: Tab) => {
    const m = meta[t.focus];
    if (t.title) return t.title;
    if (labels[t.focus]) return labels[t.focus]; // FR-69
    if (m?.busy && AGENTS.includes(m.busy)) return m.busy;
    // Sederhana: a bare terminal tab says what it is ("Terminal · gembala"), not "~" (audit u1 #15)
    if (simple) return home(m?.cwd) === "~" ? tt("tab.termHome") : `${tt("tab.term")} · ${base(m?.cwd) || "~"}`;
    return home(m?.cwd) === "~" ? "~" : base(m?.cwd) || "~";
  };
  /// Global tab order for ⌘1–⌘9
  // FR-129 (3): visible order (pinned first), the array keeps its order
  const order = $derived(wss.flatMap((w, wi) => shown(w.tabs).flatMap((t) => t.parent ? [] : [{ wi, ti: w.tabs.indexOf(t), t }])));

  async function createPane(opts: Record<string, unknown> = {}): Promise<number> {
    const profile = (opts.profile as string) ?? "shell";
    const agent = cfg?.values.profiles.find((p) => p.id === profile)?.agent ?? "shell";
    if (opts.kind === "commandcode") {
      // PLAN-CC-PANE: no PTY, restricted access; the daemon validates folder + profile. No resume yet (phase 4).
      const w = wss.find((x) => x.id === ((opts.workspace as string) ?? ws?.id));
      const from = opts.from_pane as number | undefined;
      const cwd = absPath((opts.cwd as string) ?? (from !== undefined ? meta[from]?.cwd : null) ?? w?.root ?? "~");
      const r = await call("cc.create", { workspace: w?.id ?? ws?.id, cwd, profile, agent });
      meta[r.pane] = { profile, cwd, agent, name: r.name, sig: sig(profile), kind: "commandcode", ccModel: opts.ccModel as string, ccEffort: opts.ccEffort as string, ccResume: opts.ccResume as string | undefined };
      return r.pane;
    }
    // FR-53: Claude Code accepts a session id from outside; used again when the pane is rerun
    // FR-72: the agent's own session picker = session id not known yet
    const session = opts.pick ? undefined : ((opts.session as string) ?? (agent === "claude" ? crypto.randomUUID() : undefined));
    // FR-61, C-9: account = choice when opening (or the rerun pane's account) > workspace default account > profile/Utama (daemon)
    const w = wss.find((x) => x.id === ((opts.workspace as string) ?? ws?.id));
    // shell panes follow the workspace default Claude account: a typed `claude` uses that account
    const acct = (opts.account as string | undefined) || w?.accounts?.[agent === "shell" ? "claude" : agent] || undefined;
    // FR-13: the workspace brief goes into the launch hint of every agent in that workspace
    const brief = agent !== "shell" ? w?.brief : undefined;
    // FR-114: a host workspace opens its panes on that host (the reply's id already carries the host's slot)
    const r = await ramGuarded(w?.host, (over) => call("pane.create", { workspace: ws?.id, ...opts, session, account: acct, brief, ...over }, w?.host));
    // FR-13: a read-only role on an agent without tool limits = only a hint, flagged in the pane head
    const roleWarn = ["koordinator", "planner", "reviewer"].includes(opts.role as string) && agent !== "claude";
    meta[r.pane] = { profile, cwd: null, agent, name: r.name, aliases: r.aliases, session, sig: sig(profile), acct, roleWarn, hist: r.hist, saver: r.saver === true };
    return r.pane;
  }

  /// FR-79: same as the daemon: the old name becomes this pane's alias, the new name is no longer another pane's alias
  function renamed(pane: number, r: { name: string; aliases: string[] }) {
    for (const [k, m] of Object.entries(meta)) if (+k !== pane && m.aliases?.includes(r.name)) m.aliases = m.aliases.filter((a) => a !== r.name);
    if (meta[pane]) Object.assign(meta[pane], { name: r.name, aliases: r.aliases });
  }
  /// FR-79: a replacement pane takes the old pane's name (if no other pane uses it) and carries its aliases; layout.json is untrusted
  const oldNames = (m?: Meta) => ({ name: m?.name || undefined, aliases: Array.isArray(m?.aliases) ? m.aliases : [] });

  const sig = (id: string) => JSON.stringify(cfg?.values.profiles.find((p) => p.id === id) ?? null);

  /// FR-51: a pane whose profile changed is replaced by a new pane from the latest profile in the same spot
  const relaunching = new Set<number>(); // the old pane being replaced: its pane.exit doesn't close the tab
  async function relaunch(old: number) {
    const m = meta[old];
    if (!m || relaunching.has(old)) return;
    relaunching.add(old);
    // close first: the old and new agent must not use the same session at once
    await call("pane.close", { pane: old }).catch(() => {});
    await new Promise((r) => setTimeout(r, 400));
    const id = await createPane({
      workspace: wsIdOf(old),
      profile: m.profile === "shell" ? undefined : m.profile,
      cwd: m.cwd ?? undefined,
      session: m.session,
      resume: AGENTS.includes(m.agent),
      account: m.owner?.id ?? m.acct, // FR-61: a session owned by another account resumes in its owning account
      history: m.hist, // FR-62: same spot, same history (e.g. "Resume session" on a restored shell keeps its old log)
      ...oldNames(m),
      ...(m.kind ? { kind: m.kind, ccModel: m.ccModel, ccEffort: m.ccEffort, ccResume: m.session } : {}),
    });
    for (const w of wss)
      for (const t of w.tabs)
        if (panes(t.tree).includes(old)) {
          t.tree = replace(t.tree, old, id);
          if (t.focus === old) t.focus = id;
        }
    delete meta[old];
    relaunching.delete(old);
  }

  async function refreshGit(pane: number) {
    if (!meta[pane] || dead[pane]) return; // every pane: the branch also becomes the tab subtitle (FR-52)
    const g = await call("git.status", { pane }).catch(() => null);
    if (g && meta[pane]) meta[pane].git = g;
  }

  /// FR-116: the pane whose git summary stands for its workspace in the sidebar head: one in the root folder first (a
  /// helper may sit in a worktree on another branch), then one below it, then any (on an SSH host `~` isn't expanded here)
  const wsPane = (w: Ws) => {
    const live = w.tabs.flatMap((t) => panes(t.tree)).filter((p) => meta[p] && !dead[p]);
    const cwd = (p: number) => home(meta[p].cwd);
    const root = home(w.root);
    return live.find((p) => cwd(p) === root) ?? live.find((p) => cwd(p).startsWith(`${root}/`)) ?? live[0];
  };
  /// at most once per 10 s per workspace; a request inside that window waits for its end, so the last change still shows
  const wsGitAt: Record<string, number> = {}; // time of the last or the already scheduled refresh
  function refreshWsGit(w: Ws | undefined) {
    const t = Date.now();
    if (!w || (wsGitAt[w.id] ?? 0) > t) return;
    wsGitAt[w.id] = Math.max(t, (wsGitAt[w.id] ?? 0) + 10_000);
    setTimeout(() => { const p = wsPane(w); if (p !== undefined) refreshGit(p); }, wsGitAt[w.id] - t);
  }

  async function openChanges(pane: number) {
    mdPanel = null; folderPanel = null; sharePane = null;
    if (changes) return void (changes = null);
    loadChanges(pane);
  }

  function openMd(pane: number, path: string) {
    if (!path.trim()) return;
    if (mdPanel && !canSwitch(mdDirty)) {
      mdPending = { pane, path };
      mdSwitchAsk = true;
      return;
    }
    panelW = Math.min(innerWidth * 0.7, Math.max(panelW, 620));
    changes = null; drawer = false; mdRaw = false; sharePane = null;
    mdPanel = { pane, path };
  }

  function toggleFolder(pane: number) {
    if (folderPanel?.pane === pane && !mdPanel) return void (folderPanel = null);
    if (mdPanel && !canSwitch(mdDirty)) return; // unsaved Markdown stays in front; its own question handles leaving
    panelW = Math.min(innerWidth * 0.7, Math.max(panelW, 560));
    changes = null; drawer = false; mdPanel = null; mdRaw = false; mdEditing = false; sharePane = null;
    folderPanel = { pane, dir: null };
  }

  /// FR-112: .md files from Finder (Open With, Dock drop) wait in Rust until the layout is restored. The panel is
  /// FR-109's: inside a workspace folder it opens next to a live pane there (the active workspace first); outside all of
  /// them, a new tab in the active workspace has its shell in the file's folder, so the daemon's read limit stays as is.
  let finderBusy = false;
  async function openFinder() {
    if (!restored || finderBusy || !wss.length) return;
    finderBusy = true;
    try {
      for (;;) {
        const r = await invoke<{ paths: string[]; skipped: number }>("take_opened").catch(() => ({ paths: [], skipped: 0 }));
        if (!r.paths.length && !r.skipped) break;
        if (r.skipped) say(tt("finder.skipped"));
        for (const path of r.paths) await openFromFinder(path).catch(() => {});
      }
    } finally {
      finderBusy = false;
    }
  }

  async function openFromFinder(path: string) {
    if (mdPanel?.path === path) return jumpTo(mdPanel.pane); // already in the panel: just show it
    const place = placeMd(path, wss.map((w) => w.root), at.ws);
    let pane: number | undefined;
    if (place.kind === "workspace") {
      const w = wss[place.ws];
      const t = (place.ws === at.ws ? [tab, ...w.tabs] : w.tabs).find((x) => x && panes(x.tree).some((p) => !dead[p]));
      if (t) {
        pane = dead[t.focus] ? panes(t.tree).find((p) => !dead[p]) : t.focus;
        at = { ws: place.ws, tab: w.tabs.indexOf(t) };
        zoomed = false;
      } else pane = await newTab(undefined, place.ws);
    } else pane = await newTab(undefined, at.ws, undefined, { cwd: place.dir });
    if (pane !== undefined) openMd(pane, path);
  }

  async function resolveMdSwitch(choice: "save" | "discard" | "cancel", save: () => Promise<boolean>, discard: () => void) {
    mdSwitchAsk = false;
    if (choice === "cancel") { mdPending = null; return; }
    if (choice === "save" && !(await save())) { mdPending = null; return; }
    if (choice === "discard") discard();
    if (mdPending) {
      const next = mdPending;
      mdPending = null;
      mdRaw = false;
      mdPanel = next;
    }
  }

  /// FR-23/FR-26: the Ship card in the flow view asks for the panel, not the toggle (the panel may already be open on
  /// another pane). Depends on that pane's folder, which is the run folder.
  function showChanges(pane: number) {
    if (changes && changes.pane === pane) return void refreshGit(pane);
    loadChanges(pane);
  }

  /// FR-22: the docked panel follows the focused pane; the old diff stays until the new one arrives
  async function loadChanges(pane: number) {
    const same = changes?.pane === pane;
    if (same && paneCut(pane)) return; // FR-114 (12): the machine is unreachable, what was last read stays
    // FR-23: an open card (commit message being typed) survives the refresh after an agent's turn
    changes = { pane, diff: same ? changes!.diff : null, turns: same ? changes!.turns : [], turn: same ? changes!.turn : null, act: same ? changes!.act : null };
    refreshGit(pane);
    const turns = await call("git.turns", { pane }).catch(() => []);
    if (changes?.pane !== pane) return;
    changes.turns = turns;
    if (changes.turn != null && !turns.some((t: any) => t.i === changes!.turn)) changes.turn = null;
    const diff = await (changes.turn == null ? call("git.diff", { pane }) : call("git.turn_diff", { pane, i: changes.turn })).catch(() => ({ repo: false }));
    if (changes?.pane === pane) changes.diff = diff;
  }
  /// FR-70: pick a turn (null = everything since the commit)
  function pickTurn(i: number | null) {
    if (!changes || paneCut(changes.pane)) return;
    changes.turn = i;
    changes.diff = null;
    loadChanges(changes.pane);
  }
  async function askRestore(i: number) {
    if (!changes) return;
    const pane = changes.pane;
    const r = await call("git.turn_preview", { pane, i }).catch((e) => ({ error: String(e) }));
    if (r.error) return say(tt("turn.checkFailed", { why: errText(r.error, r.args) }));
    if (!r.files.length) return say(tt("turn.same"));
    if (changes?.pane === pane) changes.ask = { i, ...r };
  }
  async function doRestore() {
    const c = changes;
    if (!c?.ask) return;
    const r = await call("git.turn_restore", { pane: c.pane, i: c.ask.i }).catch((e) => ({ error: String(e) }));
    c.ask = null;
    say(r.error ? tt("turn.restoreFailed", { why: errText(r.error, r.args) }) : ttn("turn.restored", r.restored));
    pickTurn(null);
  }
  /// FR-23: confirmation card for restoring one file / committing files; the daemon names other panes in the repo
  async function askFiles(op: "restore" | "commit", paths: string[]) {
    if (!changes) return;
    const pane = changes.pane;
    const r = await call("git.file_preview", { pane, paths }).catch((e) => ({ error: String(e) }));
    if (r.error) return say(errText(r.error));
    // FR-120: the harness worker's commit draft, carried here by "Buka perubahan" on the Ship card, fills the box once
    const draft = op === "commit" && commitDraft?.pane === pane ? commitDraft.text : "";
    if (changes?.pane === pane) changes.act = { op, ...r, message: draft };
  }
  let commitDraft = $state<{ pane: number; text: string } | null>(null);
  async function doFiles() {
    const c = changes;
    const a = c?.act;
    if (!c || !a || (a.op === "commit" && !a.message.trim())) return;
    const paths = a.files.map((f: any) => f.path);
    const r = await (a.op === "restore"
      ? call("git.file_restore", { pane: c.pane, path: paths[0] })
      : call("git.file_commit", { pane: c.pane, paths, message: a.message })
    ).catch((e) => ({ error: String(e) }));
    if (r.error) return void ((a.error = r.error), (a.args = r.args)); // card stays: e.g. a hook said why
    c.act = null;
    if (a.op === "commit") commitDraft = null;
    say(a.op === "restore" ? tt("chg.restored", { file: paths[0] }) : tt("chg.committed", { commit: r.commit }));
    loadChanges(c.pane);
  }
  let sharePane = $state<number | null>(null); // whose panel (pen 319) is open
  let panelW = $state(460); // FR-22: changes panel width, saved in the layout
  // FR-99 P2: the message drawer is a column, not a layer over the pane (it used to cover the cards' buttons, A2 no 7).
  // The grid narrows by its width like it does for the changes panel, so every card stays clickable.
  const drawerW = 360;
  const rightPad = $derived((changes ? panelW : mdPanel ? (mdEditing ? Math.min(innerWidth * 0.7, 900) : panelW) : folderPanel || sharePane !== null ? panelW : 0) + (drawer ? drawerW : 0));
  $effect(() => {
    const f = tab?.focus;
    if (changes && f !== undefined && f !== changes.pane && !dead[f]) loadChanges(f);
  });

  /// FR-14: text is sent as bracketed paste + one Enter. ESC, C0 controls other than newline/tab,
  /// and C1 controls are dropped so the content can't close the paste early.
  async function sendRich() {
    const r0 = rich;
    if (!r0) return;
    const files = (r0.files ?? []).map(quote).join(" ");
    let text = [r0.text, files].filter(Boolean).join(" ");
    // FR-15: `@file:` / `@pane:` = the daemon appends their content as labeled blocks (checks access, redacts, 32 KB)
    if (/(^|\s)@(file|pane):\S/.test(r0.text)) {
      r0.error = undefined;
      const r = await call("ctx.compose", { pane: r0.pane, text }).catch((e) => ({ error: String(e) }));
      if (r.error) return void ((r0.error = r.error), (r0.args = r.args)); // stays open, nothing sent
      text = r.body;
    }
    const clean = text.replace(/[\x00-\x08\x0b-\x1f\x7f-\x9f]/g, "");
    const bytes = new TextEncoder().encode(`\x1b[200~${clean}\x1b[201~\r`);
    call("pane.write", { pane: r0.pane, data: b64(bytes) });
    if (rich === r0) rich = null;
  }

  /// autofocus loses to the terminal that held focus (same as the palette): focus explicitly
  /// a Rich Input draft that "Suruh <agent> benerin" moved aside (another pane's): it comes back when that pane's Rich Input opens
  const richKept: Record<number, NonNullable<typeof rich>> = {};
  async function openRich(pane: number) {
    if (meta[pane]?.kind) return; // PLAN-CC-PANE: no PTY to send to
    rich = richKept[pane] ?? { pane, text: "" };
    delete richKept[pane];
    await tick();
    document.querySelector<HTMLTextAreaElement>(".rich textarea")?.focus();
  }
  const addRichFiles = (paths: string[]) => rich && (rich.files = [...new Set([...(rich.files ?? []), ...paths])]);

  /// FR-15: the real path (symlinks resolved), quoted, pasted into the prompt as bracketed paste, no Enter
  async function attach(pane: number, paths: string[], resolved = false) {
    const real: string[] = resolved ? paths : await invoke<string[]>("resolve_paths", { paths }).catch(() => []);
    if (!real.length || dead[pane]) return;
    const text = real.map(quote).join(" ") + " ";
    call("pane.write", { pane, data: b64(new TextEncoder().encode(`\x1b[200~${text}\x1b[201~`)) });
  }

  const quote = (p: string) => `'${p.replaceAll("'", "'\\''")}'`;

  async function newTab(profile?: string, wi = at.ws, account?: string, extra: Record<string, unknown> = {}): Promise<number> {
    const w = wss[wi];
    const from = wi === at.ws ? tab?.focus : undefined;
    const id = await createPane({ profile, from_pane: from, cwd: from === undefined ? w.root : undefined, workspace: w.id, account, ...extra });
    rememberAgent(w.id, profile);
    w.tabs.push({ id: uid(), title: "", tree: { pane: id }, focus: id });
    at = { ws: wi, tab: w.tabs.length - 1 };
    zoomed = false;
    return id;
  }

  /// FR-123 (8): an agent started from the phone gets a tab in its workspace; the tab you're looking at stays in front
  function phoneTab(p: { pane: number; workspace: string; agent: string; name: string; hist?: string; session?: string; account?: string }) {
    const w = wss.find((x) => x.id === p.workspace);
    if (!w || w.tabs.some((x) => panes(x.tree).includes(p.pane))) return;
    meta[p.pane] = { profile: p.agent, cwd: null, agent: p.agent, name: p.name, session: p.session, sig: sig(p.agent), acct: p.account, hist: p.hist };
    w.tabs.push({ id: uid(), title: "", tree: { pane: p.pane }, focus: p.pane });
  }

  async function splitFocused(dir: Dir) {
    if (!tab) return;
    const id = await createPane({ from_pane: tab.focus });
    tab.tree = split(tab.tree, tab.focus, dir, id);
    tab.focus = id;
    zoomed = false;
  }

  /// FR-101: harness stages are separate helper tabs under the tab that started the run.
  function adoptRun(snap: Snap) {
    const wi = wss.findIndex((w) => w.id === snap.workspace);
    // FR-86: a finished run's panes are closing; a late snapshot (the gate reply) must not bring them back
    if (wi < 0 || snap.state === "done") return;
    const w = wss[wi];
    const placed = new Set(wss.flatMap((x) => x.tabs.flatMap((t) => panes(t.tree))));
    const stages = stagePanes(snap);
    const found = w.tabs.find((t) => stages.some((s) => panes(t.tree).includes(s.pane)))?.parent;
    const parent = [runOwner[snap.run], found, newTask && wi === at.ws ? (owner ?? tab)?.id : undefined].find((id) => id && w.tabs.some((t) => t.id === id && !t.parent));
    if (parent) runOwner[snap.run] = parent;
    for (const sp of stages) {
      if (placed.has(sp.pane) || dead[sp.pane]) continue;
      const agent = sp.agent || "shell";
      meta[sp.pane] ??= { profile: agent, cwd: snap.cwd, agent, name: sp.name, status: "idle", saver: snap.saver };
      const child: Tab = { id: uid(), title: sp.name, tree: { pane: sp.pane }, focus: sp.pane, parent };
      w.tabs.push(child);
      placed.add(sp.pane);
    }
  }
  function onRun(snap: Snap) {
    runs[snap.workspace] = snap;
    adoptRun(snap);
  }
  /// banner for the moments that need you (a stage waiting on a permission already has one from its pane's status)
  function runNotice(p: { run?: string; workspace: string; notice: string; step: number | null }) {
    // FR-74 (4): switches in Pengaturan › Harness; a stage asking for permission is already the pane's own notice (FR-40),
    // so it only comes from here when that one is off
    const h = cfg?.values.harness;
    const on = p.notice === "gate" ? h?.notify_gate !== false : p.notice === "blocked" ? h?.notify_blocked !== false && cfg?.values.notify.on_blocked === false : h?.notify_done !== false;
    if (!on) return;
    const snap = runs[p.workspace];
    const ps = snap ? stagePanes(snap) : [];
    const pane = (ps.find((x) => x.step === p.step) ?? ps[ps.length - 1])?.pane;
    // FR-87: gate = "waiting for your OK", halted = "failed"; the harness switches above decide, not [notify]'s
    const kind: NoticeKind = p.notice === "gate" ? "approve" : p.notice === "blocked" ? "permission" : p.notice === "halted" ? "failed" : "done";
    notice(pane, kind, { force: true, bell: false, run: snap?.name });
  }
  /// FR-73 manual: one agent pane in the folder, the task as its first prompt. If the agent isn't ready to take it,
  /// the task lands in Rich Input so nothing is lost.
  async function startManual(o: { agent: string; task: string; cwd: string }) {
    newTask = false;
    const id = await newTab(o.agent, at.ws, undefined, { cwd: o.cwd });
    await firstMessage(id, o.task);
  }
  const absPath = (p: string) => (p.startsWith("~") ? homePath + p.slice(1) : p);

  /// FR-38: confirm when there's a process other than an idle shell
  /// pane the daemon no longer has (e.g. lost across a restart): null, so closing just drops it from its tab
  const paneInfo = (pane: number) =>
    call("pane.info", { pane }).catch((e) => {
      if (String(e).includes("no_such_pane")) return null;
      throw e;
    });
  async function askClose(pane: number) {
    if (asleep[pane]) return forgetSleeper(pane);
    if (dead[pane]) return onexit(pane);
    const info = await paneInfo(pane);
    if (!info) return onexit(pane);
    if (info.busy) confirm = { pane, name: info.name ?? "proses", close: [pane], what: "pane" };
    else await call("pane.close", { pane });
  }

  /// FR-38: closing a tab = closing all its panes, one confirmation listing the processes still running
  async function closeTabs(wi: number, ts: Tab[]) {
    ts = [...new Set(ts.flatMap((t) => [t, ...wss[wi].tabs.filter((x) => x.parent === t.id)]))];
    const ps = withUnder(ts.flatMap((t) => panes(t.tree)));
    const known = await Promise.all(ps.filter((p) => !dead[p]).map((p) => paneInfo(p).then((i) => ({ p, i }))));
    ps.filter((p) => dead[p]).concat(known.filter((x) => !x.i).map((x) => x.p)).forEach(onexit);
    const infos = known.filter((x) => x.i);
    const live = infos.map((x) => x.p);
    const busy = infos.filter((x) => x.i.busy);
    if (!busy.length) return live.forEach((p) => call("pane.close", { pane: p }).catch(() => {}));
    const t = ts.find((t) => panes(t.tree).includes(busy[0].p))!;
    at = { ws: wi, tab: wss[wi].tabs.indexOf(t) };
    zoomed = false;
    confirm = { pane: t.focus, name: busy.map((x) => x.i.name ?? "proses").join(", "), close: live, what: ts.length > 1 ? `${ts.length} tab` : "tab" };
  }

  /// Pane exits: gone from its tab; an empty tab closes; a workspace may be empty (FR-44).
  async function onexit(pane: number) {
    if (relaunching.has(pane) || asleep[pane]) return; // FR-125: a slept pane's process ends, its tab stays
    if (confirm?.pane === pane) confirm = null;
    if (setups[pane]) endSetup(pane, false);
    // FR-107: the hidden shell under a structured pane died: the link goes, closing that pane just removes it
    const over = Object.keys(meta).map(Number).find((k) => meta[k].under === pane);
    if (over !== undefined) {
      delete meta[over].under;
      delete meta[pane];
      delete dead[pane];
      return;
    }
    // FR-107: a structured pane that closes (exit, ×) gives its slot back to the shell under it, scrollback intact
    const under = meta[pane]?.under;
    if (under !== undefined && meta[under] && !dead[under]) {
      for (const w of wss)
        for (const t of w.tabs)
          if (panes(t.tree).includes(pane)) {
            t.tree = replace(t.tree, pane, under);
            if (t.focus === pane) t.focus = under;
          }
      // only a structured pane: an agent opened over the shell leaves its session card in the shell's log instead
      const { session, kind, profile, agent } = meta[pane];
      withdrawTitles(settle(nst, pane));
      forgetCc(pane);
      delete meta[pane];
      delete dead[pane];
      zoomed = false;
      if (session && kind) tick().then(() => tiles[under]?.note(tt("cc.backToShell", { name: agentName(profile), cmd: agent === "commandcode" ? "cmd" : agent, session: `${session.slice(0, 8)}…` })));
      return;
    }
    withdrawTitles(settle(nst, pane));
    for (const [wi, w] of wss.entries()) {
      const ti = w.tabs.findIndex((t) => panes(t.tree).includes(pane));
      if (ti < 0) continue;
      const t = w.tabs[ti];
      const next = neighbor(t.tree, pane, "left") ?? neighbor(t.tree, pane, "up");
      const rest = remove(t.tree, pane);
      if (rest) {
        t.tree = rest;
        if (t.focus === pane || !panes(rest).includes(t.focus)) t.focus = next ?? panes(rest)[0];
      } else {
        w.tabs.splice(ti, 1);
        const boss = w.tabs.find((x) => x.id === t.parent);
        if (boss?.grid) boss.grid = cleanGrid({ ...boss, grid: boss.grid.filter((x) => x !== t.id) }, w.tabs);
        for (const child of w.tabs.filter((x) => x.parent === t.id)) child.parent = undefined;
        if (at.ws === wi && at.tab >= ti) at.tab = Math.max(0, at.tab - 1);
      }
      if (at.ws === wi) zoomed = false;
      if (meta[pane]?.pastes?.length) invoke("forget_paste", { paths: meta[pane].pastes }).catch(() => {});
      forgetCc(pane);
      delete meta[pane];
      delete dead[pane];
      return;
    }
  }

  /// FR-45: a dead pane is replaced by a new pane from the same profile and folder; `shell` = shell only,
  /// its old agent recorded in `prev` for the "Resume session" chip
  async function restart(old: number, shell = false) {
    const m = meta[old];
    // a dead card from a dropped connection (not a real restart): if that daemon and pane are still alive, bring the
    // pane back instead of starting a second agent next to it
    if (dead[old] && m?.from && m.from.pane >= 0) {
      const live = await call("daemon.info").then(async (i) => i.boot === m.from!.boot && (await call("pane.list")).includes(m.from!.pane)).catch(() => false);
      if (live && !meta[m.from.pane]) {
        const p = m.from.pane;
        meta[p] = { ...m, from: undefined };
        for (const w of wss) for (const t of w.tabs) if (panes(t.tree).includes(old)) {
          t.tree = replace(t.tree, old, p);
          if (t.focus === old) t.focus = p;
        }
        delete meta[old];
        delete dead[old];
        return;
      }
    }
    // PLAN-CC-PANE: a structured pane comes back structured (new session until phase 4 resume), never as a shell
    if (m?.kind) shell = false;
    const id = await createPane({
      ...(m?.kind ? { kind: m.kind, ccModel: m.ccModel, ccEffort: m.ccEffort, ccResume: m.session ?? m.ccResume } : {}),
      profile: shell || m?.profile === "shell" ? undefined : m?.profile,
      cwd: m?.cwd ?? undefined,
      session: shell ? undefined : m?.session,
      resume: !shell && AGENTS.includes(m?.agent ?? ""), // FR-53: resume this pane's conversation
      workspace: wsIdOf(old),
      history: m?.hist ?? m?.from, // FR-62: same key = same history file, however many daemons stopped in between
      account: shell ? undefined : m?.acct,
      ...oldNames(m),
    });
    if (shell && m && AGENTS.includes(m.agent)) meta[id].prev = { profile: m.profile, agent: m.agent, session: m.session, acct: m.acct };
    if (shell && m?.ended) meta[id].ended = m.ended; // FR-56: the finished session card carries over to the replacement shell
    // FR-68: a typed agent that stopped with the daemon = resume card from its session id (command passes the safe pattern)
    else if (shell && m && !AGENTS.includes(m.agent) && m.busy && m.session) {
      // same as the daemon (FR-61): session owned by another account = `claude-<owner>`, otherwise the process account; plain `claude` = shell account
      const who = m.owner?.id ?? m.accountId;
      const cmd = { claude: `${who ? `claude-${who}` : "claude"} --resume ${m.session}`, codex: `codex resume ${m.session}`, opencode: `opencode --session ${m.session}`, omp: `omp --resume ${m.session}`, commandcode: `commandcode --resume ${m.session}`, gemini: "gemini --resume latest", agy: `agy --conversation ${m.session}` }[m.busy];
      if (safeResume(cmd)) meta[id].ended = { resume: cmd ?? null };
    }
    for (const w of wss)
      for (const t of w.tabs)
        if (panes(t.tree).includes(old)) {
          t.tree = replace(t.tree, old, id);
          if (t.focus === old) t.focus = id;
        }
    delete meta[old];
    delete dead[old];
  }

  /// FR-45: "Resume session" chip: the shell is replaced by its old agent with the same session id (FR-53)
  function resumePrev(pane: number) {
    const { prev, ...m } = meta[pane];
    if (!prev) return;
    meta[pane] = { ...m, ...prev };
    relaunch(pane);
  }

  /// Criterion 17: daemon force-killed = every pane shows as a dead pane (rerun button),
  /// then a new daemon is launched by the next call.
  /// A dropped connection doesn't have to mean the daemon is gone: the panes keep running inside it (a daemon before
  /// 0.1.9 shut the socket of a UI client that fell behind during a big burst, TECH 16; now it sends `pane.lag`). So
  /// ask who the daemon is first — same boot id and the pane still listed = re-attach it; a different boot id = the
  /// panes stopped with it.
  let lost = false;
  let reconnecting = $state(false); // small notice while the connection is being retried; the dead-pane card only comes after
  async function onLost() {
    if (lost) return;
    lost = true;
    confirm = null;
    changes = null;
    rich = null;
    reconnecting = true;
    // The next call reconnects. A daemon that is busy or still starting answers late, so one failed try says nothing:
    // retry with backoff (~20 s) before giving up, otherwise a live daemon's panes were marked dead on a hiccup.
    let alive = new Set<number>();
    let same = false;
    for (const wait of [500, 1000, 2000, 3000, 5000, 8000]) {
      await new Promise((r) => setTimeout(r, wait));
      try {
        const info = await call("daemon.info");
        alive = new Set<number>(await call("pane.list"));
        same = info.boot === boot;
        break;
      } catch {}
    }
    reconnecting = false;
    let next = Math.min(-1, ...Object.keys(meta).map(Number), ...Object.keys(dead).map(Number)) - 1;
    const again: number[] = [];
    for (const w of wss)
      for (const t of w.tabs)
        for (const p of panes(t.tree)) {
          if (dead[p]) continue;
          // the same daemon and the pane is still there: it outlived the connection (only its events were missed)
          if (same && alive.has(p)) {
            again.push(p);
            continue;
          }
          const id = next--;
          t.tree = replace(t.tree, p, id);
          if (t.focus === p) t.focus = id;
          meta[id] = { ...(meta[p] ?? { profile: "shell", cwd: null, agent: "", name: "" }), from: { boot, pane: p } };
          delete meta[p];
          dead[id] = true;
        }
    if (same) {
      // a new connection has no pane subscriptions: attach again (status and cwd follow from the 2 s poll)
      cfg = await call("config.get").catch(() => cfg);
      for (const p of again) tiles[p]?.reattach();
      lost = false;
      return;
    }
    try {
      boot = (await call("daemon.info")).boot;
      cfg = await call("config.get");
    } catch (e) {
      error = tt("main.daemonRestartFailed", { why: errText(e) });
    }
    lost = false;
  }

  /// FR-46: confirm only when a process is still running
  /// TECH 79.1: this Mac = `daemon.stop`; a checked host = its panes close and its daemon (phone door, Telegram bot) lives on
  async function askQuitAll() {
    const info = (pane: number) => call("pane.info", { pane }).catch(() => null);
    const row = async (key: string, label: string, ids: number[], lost = false) => {
      const infos = lost ? [] : await Promise.all(ids.map(info));
      const isAgent = (p: number, i: number) => AGENTS.includes(meta[p]?.agent) || AGENTS.includes(infos[i]?.name);
      // `busy` (any running process) decides whether to ask; the row says how many agents are in a turn
      return { key, label, lost, panes: ids, busy: infos.filter((i) => i?.busy || i?.status === "working").length,
        agents: ids.filter(isAgent).length, working: ids.filter((p, i) => isAgent(p, i) && infos[i]?.status === "working").length };
    };
    const rows = await Promise.all([
      row(QUIT_LOCAL, tt("host.thisMac"), await call("pane.list")),
      ...hosts.filter((h) => !h.off).map(async (h) => {
        const ids: number[] | null = hostState[h.name] === "ok" ? await call("pane.list", {}, h.name).catch(() => null) : null;
        return row(h.name, hostLabel(h), ids ?? [], !ids);
      }),
    ]);
    quitDlg = { rows, checked: quitChecked(rows, quitHosts), remember: Array.isArray(quitHosts) };
    // nothing to decide: no process running, and either the choice is remembered or no host has panes of its own
    const ask = rows.some((r) => r.busy) || (!Array.isArray(quitHosts) && rows.some((r) => r.key !== QUIT_LOCAL && r.panes.length));
    if (!ask) await quitAll();
  }

  async function quitAll() {
    const d = quitDlg;
    if (!d || d.busy) return;
    d.busy = true;
    d.err = undefined;
    const failed: string[] = [];
    await Promise.all(d.rows.filter((r) => r.key !== QUIT_LOCAL && !r.lost && d.checked[r.key]).map(async (r) => {
      const all = Promise.all(r.panes.map((pane) => call("pane.close", { pane }))).then(() => true, () => false);
      // 5 s per host: one that doesn't answer is named, and the app stays until the user chooses again
      if (!(await Promise.race([all, new Promise<boolean>((res) => setTimeout(() => res(false), 5000))]))) failed.push(r.label);
    }));
    if (failed.length) {
      d.busy = false;
      d.err = tt("quit.hostFail", { hosts: failed.join(", ") });
      return;
    }
    quitHosts = d.remember ? quitSave(d.rows, d.checked, quitHosts) : undefined;
    const layout = await call("layout.load").catch(() => null);
    if (layout) await call("layout.save", { layout: { ...layout, quit_hosts: quitHosts } }).catch(() => {});
    if (d.checked[QUIT_LOCAL]) await call("daemon.stop").catch(() => {});
    await invoke("quit");
  }

  const onlink = (pane: number, url: string) => (fileKind(url) ? openMd(pane, url) : (linkAsk = url));

  /// FR-30: pick a profile; agents not detected can still be picked (the pane shows how to install)
  async function openPicker() {
    const agents: Agent[] = await call("agents.detect", {}).catch(() => []);
    const missing = new Set(agents.filter((a) => !a.installed).map((a) => a.agent));
    const accs = cfg?.values.accounts ?? [];
    // FR-61: one row per account when that agent has accounts besides Utama
    const items = (cfg?.values.profiles ?? []).flatMap((p) => {
      const own = accs.filter((a) => a.agent === p.agent);
      const base = { ...p, missing: missing.has(p.agent), key: p.id, label: p.name, account: undefined as string | undefined };
      return own.length ? [{ id: "utama", name: tt("acc.main") }, ...own].map((a) => ({ ...base, key: `${p.id}:${a.id}`, label: `${p.name} · ${a.name}`, account: a.id })) : [base];
    });
    picker = { items, sel: 0 };
  }

  function pick(i: number) {
    const p = picker?.items[i];
    picker = null;
    if (p) newTab(p.id === "shell" ? undefined : p.id, at.ws, p.account);
  }

  /// FR-61: Login button = a new pane with that account + a hint card; Gembala types nothing into the terminal
  async function loginAccount(id: string, name: string) {
    settingsOpen = false;
    const pane = await newTab("claude", at.ws, id);
    if (meta[pane]) meta[pane].login = name;
  }

  async function openLink() {
    const url = linkAsk;
    linkAsk = "";
    await invoke("open_url", { url }).catch(() => {});
  }

  function goto(i: number) {
    const o = order[i];
    if (!o) return;
    at = { ws: o.wi, tab: o.ti };
    zoomed = false;
  }

  /// Actions from the menu (native key equivalents, see lib.rs). `⌘` belongs to the app, the rest to the terminal (FR-39).
  let last = { id: "", at: 0 };
  function run(id: string) {
    if (id === "app.quit_all") return askQuitAll();
    if (id === "app.settings") return void (settingsOpen = !settingsOpen);
    if (settingsOpen || showKey || picker || editing || rich || pal || lempar || newTask) return;
    if (confirm || quitAsk || linkAsk || wsAsk) return;
    // one key can arrive through the menu and keydown at once; don't run twice
    if (id === last.id && performance.now() - last.at < 150) return;
    last = { id, at: performance.now() };
    const [, group, arg] = id.split(".");
    const cur = order.findIndex((o) => o.wi === at.ws && o.ti === at.tab);
    if (id === "msg.drawer") return void openDrawer("msgs");
    if (id === "msg.tasks") return void openDrawer("tasks");
    if (id === "msg.stop")
      return void call("msg.pause", { on: !msgData?.paused })
        .then(refreshMsgs)
        .catch((e) => (error = errText(e)));
    if (id === "msg.compose") {
      compose = { to: targets[0]?.pane ?? null, body: "", force: false, error: "" };
      return;
    }
    if (id === "md.raw.toggle" && mdPanel) return void (mdRaw = !mdRaw);
    // actions without a tab: a workspace may be empty (FR-44)
    if (id === "tab.new") return void openPicker();
    if (id === "task.new") return void (newTask = true);
    if (id === "tab.sidebar") return void (sidebar = !sidebar);
    if (id === "tab.search") return void openPalette();
    if (id === "tab.prev") return goto((cur + order.length - 1) % order.length);
    if (id === "tab.next") return goto((cur + 1) % order.length);
    if (id === "tab.helper.owner") return void goOwner();
    if (id === "tab.helper.next") return void nextHelper(1);
    if (id === "tab.helper.prev") return void nextHelper(-1);
    if (id === "tab.helper.compare") return void toggleJejerin();
    if (id === "pane.attention.next") {
      if (!queue.length) return;
      const i = queue.findIndex((q) => q.p === tab?.focus);
      return jumpTo(queue[(i + 1) % queue.length].p);
    }
    if (group === "goto") return goto(+arg - 1);
    if (!tab) return;
    if (group === "split") splitFocused(arg === "down" ? "col" : "row");
    else if (group === "focus" && !zoomed) tab.focus = neighbor(tab.tree, tab.focus, arg as Arrow) ?? tab.focus;
    else if (group === "resize" && !single) tab.tree = nudge(tab.tree, tab.focus, arg as Arrow);
    else if (group === "swap" && !single) {
      // FR-37: the focused pane swaps places with its neighbor; focus follows the moved pane
      const other = neighbor(tab.tree, tab.focus, arg as Arrow);
      if (other !== null) tab.tree = swap(tab.tree, tab.focus, other);
    }
    else if (id === "pane.zoom.toggle") zoomed = !zoomed;
    else if (id === "pane.move.newtab") moveToNewTab();
    else if (id === "pane.input.rich") openRich(tab.focus);
    else if (id === "pane.diff.toggle") openChanges(tab.focus);
    else if (id === "pane.proc.kill" && meta[tab.focus]?.kind) {
      // PLAN-CC-PANE: no process group to signal from here; the daemon cancels its own run (SIGINT → SIGTERM → SIGKILL)
      const pane = tab.focus;
      call("pane.info", { pane }).then((i) => i?.busy && i.runId && call("cc.cancel", { pane, runId: i.runId })).catch(() => {});
    } else if (id === "pane.proc.kill") call("pane.kill", { pane: tab.focus });
    else if (id === "pane.proc.close") askClose(tab.focus);
    else if (id === "term.find") tiles[tab.focus]?.openFind();
    else if (id === "term.clear") tiles[tab.focus]?.clearScreen();
    else if (id === "term.block.prev" || id === "term.block.next") tiles[tab.focus]?.jump(arg === "prev" ? -1 : 1);
    else if (id === "term.zoom.in") zoom = Math.min(16, zoom + 1);
    else if (id === "term.zoom.out") zoom = Math.max(-6, zoom - 1);
    else if (id === "term.zoom.reset") zoom = 0;
    else if (id.startsWith("term.zoom.pane") && meta[tab.focus]) {
      const m = meta[tab.focus];
      m.zoom = arg === "pane_reset" ? 0 : Math.max(-6, Math.min(16, (m.zoom ?? 0) + (arg === "pane_in" ? 1 : -1)));
    }
    // zoom without a sign = current size unknown; numbers match Settings > Appearance > Font size
    if (id.startsWith("term.zoom")) {
      const base = cfg?.values.ui.font_size ?? 13;
      const pz = id.startsWith("term.zoom.pane") ? (meta[tab.focus]?.zoom ?? 0) : 0;
      say(tt(pz ? "main.zoomPane" : "main.zoom", { n: Math.max(6, base + zoom + pz), base }));
    }
  }

  /// FR-39: palette = tabs, profiles, and every action with its shortcut (doubles as the shortcut list).
  /// Gembala.pen 03: titled groups, agent icons, right-aligned shortcuts, hint footer.
  type PalItem = { label: string; hint: string; kind: "tab" | "profile" | "action"; agent?: string; icon?: "plan" | "search"; go: () => void };
  type PalGroup = { title: string; items: PalItem[] };
  async function openPalette() {
    // ⌘P again = close
    if (pal) return void (pal = null);
    const [keys] = await invoke<[[string, string, string][], string[]]>("shortcuts").catch(() => [[]] as any);
    pal = { q: "", sel: 0, keys };
    // autofocus can lose to a pane editor grabbing focus; without focus the palette can't be used/closed
    await tick();
    document.querySelector<HTMLInputElement>(".palette input")?.focus();
    setTimeout(() => pal && document.querySelector<HTMLInputElement>(".palette input")?.focus(), 50);
  }
  const palGroups = $derived.by((): PalGroup[] => {
    if (!pal) return [];
    // tab row icon and status use the same rules as the sidebar (FR-4/52), not a new copy
    const tabs: PalItem[] = order.map((o, i) => {
      const st = tabStatus(o.t);
      const agent = panes(o.t.tree).map(agentOf).find(Boolean) ?? "";
      // one workspace = shortcuts only (Gembala.pen 03); more than one = workspace name too, so twin tabs can be told apart
      const key = i < 9 ? combo(`tab.goto.${i + 1}`) : "";
      return {
        label: [paneLabel(o.t.focus), title(o.t), stText(st)].filter(Boolean).join(" · "),
        hint: wss.length > 1 ? [wss[o.wi].name, key].filter(Boolean).join(" · ") : key,
        kind: "tab",
        agent,
        go: () => goto(i),
      };
    });
    const profiles: PalItem[] = [
      ...(cfg?.values.profiles ?? []).map((p) => ({
        label: p.name,
        hint: simple ? "" : p.command || "$SHELL",
        kind: "profile" as const,
        agent: p.agent === "shell" ? "" : p.agent,
        go: () => newTab(p.id === "shell" ? undefined : p.id),
      })),
      // PLAN-CC-PANE: the same Command Code profile as a structured pane
      ...(cfg?.values.profiles ?? []).filter((p) => ["commandcode", "agy", "omp"].includes(p.agent) && structuredOn(p.agent)).map((p) => ({
        label: tt("cc.newStructured", { name: p.name }),
        hint: tt("cc.badge"),
        kind: "profile" as const,
        agent: p.agent,
        go: () => newTab(p.id, at.ws, undefined, { kind: "commandcode" }),
      })),
    ];
    const actions: PalItem[] = [
      { label: tt("md.open"), hint: "", kind: "action", go: () => {
        mdPickerPath = "";
        mdPicker = true;
      } },
      ...pal.keys.filter(([id]) => !id.startsWith("tab.goto.") && id !== "tab.search").map(([id, label, key]) => ({ label, hint: pretty(key), kind: "action" as const, go: () => run(id) })),
      ...(simple ? [] : [{ label: tt("act.worktree"), hint: tt("act.worktreeHint"), kind: "action" as const, go: () => openWorktree() }]),
      { label: tt("act.template"), hint: tt("act.templateHint"), kind: "action", go: () => openTemplate() },
      ...pickable.map((p) => ({ label: tt("act.pickSessionOf", { name: p.label }), hint: tt("act.pickSessionHint"), kind: "action" as const, go: () => newTab(p.id, at.ws, p.account, { pick: true }) })),
      { label: tt("hn.newTask"), hint: "", kind: "action", go: () => (newTask = true) },
      { label: tt("rep.title"), hint: "", kind: "action", go: () => (reportDraft = { title: "", body: "" }) },
      { label: tt("act.newWs"), hint: "", kind: "action", go: addWorkspace },
      ...(simple ? [] : [{ label: editorOn ? tt("act.editorOff") : tt("act.editorOn"), hint: "", kind: "action" as const, go: () => call("config.set", { section: "ui", key: "input_editor", value: !editorOn }).catch(() => {}) }]),
      { label: tt("act.renameTab"), hint: "", kind: "action", go: () => tab && (editing = { kind: "tab", id: tab.id, value: title(tab) }) },
      { label: tt("act.renameWs"), hint: "", kind: "action", go: () => ws && (editing = { kind: "ws", id: ws.id, value: ws.name }) },
      { label: tt("set.title"), hint: keyText("Cmd+,"), kind: "action", go: () => (settingsOpen = true) },
      { label: tt("set.diag.whatsNew"), hint: "", kind: "action", go: openWhatsNew },
      // FR-77: Atur pakai AI from the palette (recipe, Gembala settings or agent instructions)
      { label: `${tt("hn.set.aiTitle")}…`, hint: "", kind: "action", go: () => ((aiOpen = ""), (settingsSec = "harness"), (settingsOpen = true)) },
      { label: tt("act.quitAll"), hint: "", kind: "action", go: askQuitAll },
    ];
    const words = pal.q.toLowerCase().split(/\s+/).filter(Boolean);
    const hay = (it: PalItem) => `${it.label} ${it.hint}`.toLowerCase();
    // order: exact matches first, then recently used; stable sort = original order for the rest
    const rank = (it: PalItem) => {
      const r = recent.indexOf(it.label);
      return (words.every((w) => hay(it).includes(w)) ? 0 : 1000) + (r < 0 ? 100 : r);
    };
    const matched = [...tabs, ...profiles, ...actions].filter((it) => words.every((w) => fuzzy(hay(it), w))).sort((a, b) => rank(a) - rank(b));
    // a row shows once: top results first, then recently used, the rest per kind
    const top = words.length ? matched.slice(0, 3) : [];
    const rest = matched.slice(top.length);
    const recycled = rest.filter((it) => recent.includes(it.label)).sort((a, b) => recent.indexOf(a.label) - recent.indexOf(b.label));
    const left = rest.filter((it) => !recent.includes(it.label));
    const group = (title: string, items: PalItem[]) => ({ title, items });
    // pen 208: nothing matches: what was typed becomes a task or a search instead of a dead end
    const q = pal.q.trim();
    if (!matched.length && q) {
      const find = pal.keys.find(([id]) => id === "term.find");
      return [group(tt("pal.noneAsk"), [
        { label: tt("pal.asTask"), hint: q, kind: "action", icon: "plan", go: () => ((newTaskText = q), (newTask = true)) },
        ...(tab && tiles[tab.focus] ? [{ label: tt("pal.findHere"), hint: find ? pretty(find[2]) : "", kind: "action" as const, icon: "search" as const, go: () => tiles[tab!.focus]?.openFind() }] : []),
      ])];
    }
    return [
      group(tt("pal.match"), top),
      group(tt("pal.recent"), recycled),
      group(tt("pal.tabs"), left.filter((it) => it.kind === "tab")),
      group(tt("pal.profiles"), left.filter((it) => it.kind === "profile")),
      group(tt("pal.actions"), left.filter((it) => it.kind === "action")),
    ].filter((g) => g.items.length > 0);
  });
  const palItems = $derived(palGroups.flatMap((g) => g.items));
  /// what's drawn: group title, then its rows; the selection index follows this order so ↑↓ doesn't stop at titles
  const palRows = $derived.by(() => {
    const rows: ({ kind: "head"; h: string } | { kind: "item"; it: PalItem; i: number })[] = [];
    let i = 0;
    for (const g of palGroups) {
      rows.push({ kind: "head", h: g.title });
      for (const it of g.items) rows.push({ kind: "item", it, i: i++ });
    }
    return rows;
  });
  /// word letters searched in order (gaps allowed): "spl ri" matches "split right"
  const fuzzy = (hay: string, w: string) => {
    let i = 0;
    for (const c of hay) if (c === w[i]) i++;
    return i === w.length;
  };
  // recently used palette actions (per-user convenience; storage may fail = ignored)
  let recent: string[] = (() => {
    try {
      return JSON.parse(localStorage.getItem("gembala.palet.terakhir") ?? "[]");
    } catch {
      return [];
    }
  })();
  $effect(() => {
    if (pal) void pal.sel, document.querySelector(".pallist .on")?.scrollIntoView({ block: "nearest" });
  });
  function palRun(i: number) {
    const it = palItems[i];
    pal = null;
    if (!it) return;
    recent = [it.label, ...recent.filter((l) => l !== it.label)].slice(0, 20);
    try {
      localStorage.setItem("gembala.palet.terakhir", JSON.stringify(recent));
    } catch {}
    it.go();
    if (editing) sidebar = true; // rename happens in the sidebar
  }

  /// Right-click menu (FR-37, FR-44, FR-52), HTML so the color submenu can be a swatch panel (Gembala.pen 08).
  /// Opened by keyboard (no pointer position) = below the element that was activated.
  let menu = $state<MenuAt | null>(null);
  function popup(e: MouseEvent, items: MItem[]) {
    e.preventDefault();
    e.stopPropagation();
    const r = (e.target as Element | null)?.getBoundingClientRect();
    menu = e.clientX || e.clientY || !r ? { x: e.clientX, y: e.clientY, items } : { x: r.left, y: r.bottom, items };
  }
  const copy = (text: string | null | undefined) =>
    text && invoke("copy_text", { text }).then(() => say(tt("common.copied")), () => say(tt("chg.copyFailed")));

  // short feedback for actions with no visible result (BRD section 11); role=status = read out by VoiceOver
  let toast = $state("");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function say(msg: string) {
    toast = msg;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 1800);
  }

  /// Gembala.pen 08 order. No rename shortcut exists, so none is shown; the close-pane key closes this tab
  /// only when it is the active tab with a single pane, so only then is it shown.
  async function tabMenu(e: MouseEvent, wi: number, t: Tab) {
    e.preventDefault();
    e.stopPropagation();
    const ti = wss[wi].tabs.indexOf(t);
    const others = wss.map((w, j) => [w.name, () => moveTab(wi, wss[wi].tabs.indexOf(t), j, w.tabs.length)] as MItem).filter((_, j) => j !== wi);
    const [keys] = await invoke<[[string, string, string][], string[]]>("shortcuts").catch(() => [[], []] as [[string, string, string][], string[]]);
    const closeKey = t === tab && panes(t.tree).length === 1 ? keys.find(([id]) => id === "pane.proc.close")?.[2] : "";
    // FR-129 (3), pen 198: what you do to an agent first, the tab's own things after
    const need = needList.find((r) => r.pane !== null && panes(t.tree).includes(r.pane));
    const files = meta[t.focus]?.git?.files ?? 0;
    const quiet = muted(t, Date.now());
    const below = belowOf(wss[wi].tabs, t);
    const mute = (kind: "hour" | "morning" | "on"): MItem => [tt(`side.mute.${kind}`), () => (t.mute = muteEnd(kind, Date.now()))];
    popup(e, [
      [tt("side.t.answer"), () => need && goNeed(need), !!need, undefined, { icon: "hand", key: combo("pane.attention.next") }],
      [tt("side.t.beside"), () => tab && movePaneToTab(t, t.focus, tab), !!tab && t !== tab && !t.parent && !wss[wi].tabs.some((x) => x.parent === t.id), undefined, { icon: "split" }],
      [tt("side.t.sendTo", { name: title(t) }), () => (compose = { to: t.focus, body: "", force: false, error: "" }), true, undefined, { icon: "send" }],
      [tt("side.t.changes"), () => ((at = { ws: wi, tab: ti }), showChanges(t.focus)), !!meta[t.focus]?.git, undefined, { icon: "diff", key: files ? tt("side.t.files", { n: files }) : "" }],
      ...(t.parent ? [] : [[tt(t.pinned ? "side.t.unpin" : "side.t.pin"), () => (t.pinned = t.pinned ? undefined : true), true, undefined, { icon: "pin" }] as MItem]),
      "-",
      [tt("menu.rename"), () => (editing = { kind: "tab", id: t.id, value: title(t) }), true, undefined, { icon: "rename" }],
      [tt("menu.color"), colorMenu(t.color, (c) => (t.color = c)), true, undefined, { icon: "color", title: tt("menu.tabColor"), hint: tt("menu.tabColorHint") }],
      [tt("menu.moveToWs"), others.length ? others : () => {}, others.length > 0, undefined, { icon: "move" }],
      quiet
        ? [tt("side.mute.off"), () => (t.mute = undefined), true, undefined, { icon: "bell" }]
        : [tt("side.mute"), [mute("hour"), mute("morning"), mute("on")], true, undefined, { icon: "bellOff", title: tt("side.mute"), hint: tt("side.mute.hint") }],
      [tt("menu.copyFolder"), () => copy(meta[t.focus]?.cwd), true, undefined, { icon: "copy" }],
      [tt("act.worktree"), () => ((at = { ws: wi, tab: ti }), openWorktree(wi))],
      // FR-125: only a host pane sleeps, and not in the middle of a turn
      ...(hostOf(t.focus) && !dead[t.focus] ? [[tt("menu.sleep"), () => sleepPane(t.focus), !paneCut(t.focus) && !["working", "blocked"].includes(meta[t.focus]?.status ?? "")] as MItem] : []),
      "-",
      [tt("menu.closeTab"), () => closeTabs(wi, [t]), true, undefined, { icon: "close", key: closeKey ? pretty(closeKey) : "" }],
      [tt("menu.closeOthers"), () => closeTabs(wi, wss[wi].tabs.filter((x) => x !== t)), wss[wi].tabs.length > 1],
      [tt("menu.closeBelow"), () => closeTabs(wi, below), below.length > 0],
      ...(meta[t.focus]?.git?.branch?.startsWith("gembala/") ? [[tt("menu.closeWorktree"), () => removeWorktree(wi, t), true, undefined, { danger: true }] as MItem] : []),
    ]);
  }

  /// FR-52: new tab from a profile in a given workspace (the + button in the workspace head)
  async function profileMenu(e: MouseEvent, wi: number) {
    e.preventDefault();
    e.stopPropagation();
    const agents: Agent[] = await call("agents.detect", {}).catch(() => []);
    const missing = new Set(agents.filter((a) => !a.installed).map((a) => a.agent));
    popup(e, [
      ...(cfg?.values.profiles ?? []).map((p) => [`${p.name}${missing.has(p.agent) ? ` (${tt("main.notInstalled")})` : ""}`, () => newTab(p.id === "shell" ? undefined : p.id, wi)] as MItem),
      ...(cfg?.values.profiles ?? []).filter((p) => ["commandcode", "agy", "omp"].includes(p.agent) && structuredOn(p.agent) && !missing.has(p.agent)).map((p) => [tt("cc.newStructured", { name: p.name }), () => newTab(p.id, wi, undefined, { kind: "commandcode" })] as MItem),
      "-",
      [tt("act.worktree"), () => openWorktree(wi)],
      [tt("act.template"), () => openTemplate(wi)],
      pickable.length
        ? [tt("act.pickSession"), pickable.map((p) => [p.label, () => newTab(p.id, wi, p.account, { pick: true })] as MItem)]
        : [tt("act.pickSession"), () => {}, false],
    ]);
  }

  /// FR-129 (2), pen 196: right click on the empty part of the sidebar
  function sideMenu(e: MouseEvent) {
    e.preventDefault();
    const size = (label: string, tile: string, on: boolean, go: () => void): MItem => [label, go, true, undefined, { tile, on }];
    const show = (label: string, k: keyof SideShow): MItem => [label, () => (sideShow = { ...sideShow, [k]: !sideShow[k] }), true, undefined, { check: sideShow[k] }];
    popup(e, [
      [tt("side.m.size"), () => {}, false, undefined, { head: true, key: combo("tab.sidebar") }],
      size(tt("side.m.full"), "full", sidebar && sideSize === "full", () => ((sideSize = "full"), (sidebar = true))),
      size(tt("side.m.compact"), "compact", sidebar && sideSize === "compact", () => ((sideSize = "compact"), (sidebar = true))),
      size(tt("side.m.fold"), "fold", !sidebar, () => (sidebar = false)),
      "-",
      [tt("side.m.show"), () => {}, false, undefined, { head: true }],
      show(tt("side.m.load"), "load"),
      show(tt("side.m.model"), "model"),
      show(tt("side.m.quota"), "quota"),
      "-",
      [tt("side.m.needOnly"), () => (needOnly = !needOnly), true, undefined, { icon: "hand", on: needOnly }],
      [tt("side.m.foldAll"), () => wss.forEach((w) => (w.collapsed = true)), wss.some((w) => !w.collapsed), undefined, { icon: "collapse" }],
      "-",
      [tt("side.m.newWs"), () => void addWorkspace(), true, undefined, { icon: "plus" }],
    ]);
  }

  /// Gembala.pen 13 order
  function wsMenu(e: MouseEvent, wi: number) {
    const w = wss[wi];
    // FR-61: default Claude account for new panes in this workspace (the human's choice, C-9)
    const accts = [{ id: "utama", name: tt("acc.main") }, ...(cfg?.values.accounts ?? []).filter((a) => a.agent === "claude")];
    const cur = accts.find((a) => a.id === (w.accounts?.claude ?? "utama"));
    popup(e, [
      [tt("menu.rename"), () => (editing = { kind: "ws", id: w.id, value: w.name }), true, undefined, { icon: "rename" }],
      [tt("menu.changeFolder"), () => changeRoot(w), true, undefined, { icon: "folder" }],
      [tt("menu.brief"), () => (briefDlg = { wi, text: w.brief ?? "" }), true, undefined, { icon: "rename" }],
      [tt("act.template"), () => openTemplate(wi), true, undefined, { icon: "account" }],
      [tt("menu.color"), colorMenu(w.color, (c) => (w.color = c ?? null)), true, undefined, { icon: "color", title: tt("menu.wsColor"), hint: tt("menu.wsColorHint") }],
      ...(accts.length > 1
        ? [[tt("menu.defaultAccount", { name: cur?.name ?? tt("acc.main") }), accts.map((a): MItem => [a.name, () => void (w.accounts = { ...w.accounts, claude: a.id }), true, undefined, { on: a === cur }]), true, undefined, { icon: "account" }] as MItem]
        : []),
      [w.collapsed ? tt("menu.expand") : tt("menu.collapse"), () => (w.collapsed = !w.collapsed), true, undefined, { icon: "collapse" }],
      [tt("menu.deleteWs"), () => askRemoveWorkspace(wss.indexOf(w)), wss.length > 1, undefined, { icon: "delete", danger: true }],
    ]);
  }

  /// FR-37: klik kanan terminal
  function paneMenu(e: MouseEvent, pane: number) {
    const tile = tiles[pane];
    const blk = tile?.blockAt(e.clientY); // FR-58: command block under the cursor
    popup(e, [
      [tt("tile.copy"), () => copy(tile?.selection()), !!tile?.selection()],
      [tt("menu.paste"), async () => tile?.paste(await invoke<string>("paste_text").catch(() => ""))],
      "-",
      [tt("menu.copyBlockCmd"), () => copy(blk?.cmd), !!blk?.cmd],
      [tt("menu.copyBlockOut"), () => copy(blk?.output), !!blk?.output],
      // FR-58: the block's command goes into the editor to edit and run again (like Warp)
      [tt("menu.reuse"), () => blk && ((draft[pane] = blk.cmd), document.querySelector<HTMLTextAreaElement>(`[data-editor="${pane}"]`)?.focus()), !!blk?.cmd && editorShown(pane)],
      "-",
      [tt("menu.splitRight"), () => splitFocused("row")],
      [tt("menu.splitDown"), () => splitFocused("col")],
      [zoomed ? tt("menu.unzoom") : tt("menu.zoom"), () => (zoomed = !zoomed), zoomed || (!!tab && panes(tab.tree).length > 1)],
      [tt("menu.clear"), () => tile?.clearScreen()],
      "-",
      [tt("menu.handoff"), () => (handDlg = { pane, to: "" }), !!paneAgent(pane)],
      [tt("menu.closePane"), () => askClose(pane)],
    ]);
  }

  /// FR-44: a new root folder applies to new tabs; existing tabs stay in their folders
  async function changeRoot(w: Ws) {
    const path = await invoke<string | null>("pick_folder");
    if (path) w.root = home(path);
  }

  /// `at` keeps pointing at the same tab after the order changes
  function keepAt(change: () => void) {
    const tid = tab?.id;
    const wid = ws?.id;
    change();
    const wi = wss.findIndex((w) => w.tabs.some((t) => t.id === tid));
    at = wi >= 0 ? { ws: wi, tab: wss[wi].tabs.findIndex((t) => t.id === tid) } : { ws: Math.max(0, wss.findIndex((w) => w.id === wid)), tab: 0 };
  }

  /// FR-52: tab moves position or workspace; the daemon is told its panes' new workspace (access rules SEC-4/21)
  function moveTab(wi: number, ti: number, to: number, index: number) {
    keepAt(() => {
      const [t] = wss[wi].tabs.splice(ti, 1);
      const children = t.parent ? [] : wss[wi].tabs.filter((x) => x.parent === t.id);
      for (const child of children) wss[wi].tabs.splice(wss[wi].tabs.indexOf(child), 1);
      if (t.parent && wi !== to) t.parent = undefined;
      wss[to].tabs.splice(Math.min(index, wss[to].tabs.length), 0, t);
      wss[to].tabs.splice(wss[to].tabs.indexOf(t) + 1, 0, ...children);
      if (wi !== to) for (const moved of [t, ...children]) for (const p of panes(moved.tree)) if (!dead[p]) call("pane.workspace", { pane: p, workspace: wss[to].id }).catch(() => {});
    });
  }

  /// FR-44/52: drag tabs and workspaces in the sidebar (pointer, not HTML drag: WKWebView + Tauri file drop).
  /// Pen screen 09: the source row stays in place (faded), its copy follows the cursor, a blue insertion line where it drops;
  /// other rows don't shift. Target = nearest row by Y (gaps between rows count). Esc = cancel.
  function startDrag(e: PointerEvent, kind: "tab" | "ws", wi: number, ti = -1) {
    if (e.button !== 0 || editing) return;
    const row = e.currentTarget as HTMLElement;
    const side = row.closest<HTMLElement>(".side")!;
    const [x0, y0] = [e.clientX, e.clientY];
    let ghost: HTMLElement | null = null;
    let esc = false;
    const move = (m: PointerEvent) => {
      if (esc || (!dragging && Math.hypot(m.clientX - x0, m.clientY - y0) < 5)) return;
      if (!ghost) {
        // the row copy is wrapped in an empty copy of its .wsg, so the block color and accent line still apply
        const g = row.parentElement!.getBoundingClientRect();
        ghost = document.createElement("div");
        ghost.className = "dragghost"; // not "ghost": that global class overrides editor suggestions and block buttons
        ghost.append(row.parentElement!.cloneNode(false));
        ghost.firstChild!.appendChild(row.cloneNode(true));
        Object.assign(ghost.style, { left: `${g.left}px`, top: `${row.getBoundingClientRect().top}px`, width: `${g.width}px` });
        document.body.append(ghost);
      }
      ghost.style.transform = `translate(${m.clientX - x0}px, ${m.clientY - y0}px)`;
      const y = m.clientY;
      let over: { wi: number; ti: number; pin?: boolean };
      let top: number;
      let box: DOMRect; // kartu workspace tujuan: lebar garis sisip
      if (kind === "ws") {
        // workspace block = .wsg card; insert before/after the nearest card
        const gs = [...side.querySelectorAll<HTMLElement>(".wsg")].map((el) => el.getBoundingClientRect());
        const j = nearest(gs, y);
        const after = y > (gs[j].top + gs[j].bottom) / 2;
        over = { wi: j + +after, ti: -1 };
        top = after ? gs[j].bottom + 1 : gs[j].top - 4;
        box = gs[j];
      } else {
        // every sidebar row in DOM order: workspace head, tabs, "+ Tab" of an empty workspace
        const els = [...side.querySelectorAll<HTMLElement>("[data-k]")];
        const rs = els.map((el) => el.getBoundingClientRect());
        const k = nearest(rs, y);
        const el = els[k];
        const head = el.dataset.ti === undefined;
        // workspace head (also collapsed, or "+ Tab" of an empty workspace) = drops at that workspace's first position
        const after = head || y > (rs[k].top + rs[k].bottom) / 2;
        // FR-129: dropped among pinned tabs = pinned, among the rest = not (a workspace head = the top of the list)
        const tw = wss[+el.dataset.wi!];
        const pin = !!(head ? shown(tw.tabs)[0] : tw.tabs[+el.dataset.ti!])?.pinned;
        over = { wi: +el.dataset.wi!, ti: head ? 0 : +el.dataset.ti! + +after, pin };
        top = after ? rs[k].bottom : rs[k].top - 2;
        box = el.parentElement!.getBoundingClientRect();
      }
      dragging = { kind, wi, ti, over, line: { top, left: box.left, width: box.width } };
    };
    const key = (k: KeyboardEvent) => {
      if (k.key !== "Escape" || !dragging) return;
      k.preventDefault();
      k.stopPropagation();
      esc = true;
      stop();
      window.addEventListener("pointerup", up); // the click ending a cancelled drag is still swallowed
    };
    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", stop);
      window.removeEventListener("keydown", key, true);
      ghost?.remove();
      const d = dragging;
      dragging = null;
      return d;
    };
    const up = () => {
      const d = stop();
      if (!d && !esc) return;
      // the click ending a drag doesn't also move the tab (click comes right after pointerup, if at all)
      const eat = (c: MouseEvent) => c.stopPropagation();
      window.addEventListener("click", eat, true);
      setTimeout(() => window.removeEventListener("click", eat, true), 0);
      if (!d) return;
      if (d.kind === "ws") {
        const to = d.over.wi - +(d.over.wi > d.wi);
        if (to !== d.wi) keepAt(() => wss.splice(to, 0, ...wss.splice(d.wi, 1)));
      } else {
        const to = d.over.ti - +(d.over.wi === d.wi && d.over.ti > d.ti);
        const t = wss[d.wi].tabs[d.ti];
        if (!t.parent) t.pinned = d.over.pin || undefined;
        if (d.over.wi !== d.wi || to !== d.ti) moveTab(d.wi, d.ti, d.over.wi, to);
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", stop);
    window.addEventListener("keydown", key, true);
  }
  function nearest(rs: { top: number; bottom: number }[], y: number) {
    const gap = (r: { top: number; bottom: number }) => Math.max(r.top - y, y - r.bottom, 0);
    return rs.reduce((b, r, i) => (gap(r) < gap(rs[b]) ? i : b), 0);
  }

  /// FR-52: lebar sidebar diseret
  function dragSide(e: PointerEvent) {
    const move = (m: PointerEvent) => (sideW = Math.min(480, Math.max(SIDE_MIN, m.clientX)));
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    e.preventDefault();
  }

  /// FR-56: Resume button. Agent profile pane: rerun its profile with the session id (hook flags stay);
  /// agent typed by hand: the resume command is typed into the idle shell.
  async function resumeEnded(pane: number) {
    const m = meta[pane];
    const cmd = m?.ended?.resume;
    if (!m || !cmd) return;
    delete m.ended;
    if (AGENTS.includes(m.agent)) return relaunch(pane);
    const info = await call("pane.info", { pane }).catch(() => ({ busy: true }));
    // Ctrl+U first: leftover text on the zsh line (e.g. a pasted image path) would become part of the command
    if (!info.busy) call("pane.write", { pane, data: b64(new TextEncoder().encode(`\x15${cmd}\r`)) });
  }

  const stop = (e: KeyboardEvent) => {
    e.preventDefault();
    e.stopPropagation();
  };

  /// Confirm cards, the profile picker, and ⌘⇧↩ capture keys; the rest belongs to the terminal.
  function onKey(e: KeyboardEvent) {
    if (picker) {
      const n = picker.items.length;
      if (e.key === "ArrowDown") picker.sel = (picker.sel + 1) % n;
      else if (e.key === "ArrowUp") picker.sel = (picker.sel + n - 1) % n;
      else if (e.key === "Enter") pick(picker.sel);
      else if (e.key === "Escape") picker = null;
      else if (/^[1-9]$/.test(e.key)) pick(+e.key - 1);
      return stop(e);
    }
    if (settingsOpen && !quitAsk) {
      // Esc in a Settings field = cancel the field, not close Settings
      const typing = document.activeElement instanceof HTMLInputElement || document.activeElement instanceof HTMLTextAreaElement;
      if (e.key === "Escape" && !typing) {
        settingsOpen = false;
        e.preventDefault();
      }
      return; // controls in Settings take keys as usual
    }
    if (showKey) return; // the card builder handles its own keys
    if (rich || pal || lempar) return; // the Rich Input textarea, palette, and hand-off bar handle their own keys
    if (compose) {
      if (e.key === "Escape") (compose = null), stop(e);
      return;
    }
    if (jejerin && e.key === "Escape") return void ((jejerin = null), stop(e));
    if (drawer && e.key === "Escape") {
      drawer = false;
      return stop(e);
    }
    if (bell && e.key === "Escape") {
      bell = false;
      return stop(e);
    }
    if (changes && e.key === "Escape") {
      if (changes.act) changes.act = null;
      else changes = null;
      return stop(e);
    }
    if (editing) {
      if (e.key === "Escape") {
        editing = null;
        stop(e);
      }
      return; // input boxes in the sidebar take keys as usual
    }
    if (renameError && (e.key === "Enter" || e.key === "Escape")) {
      renameError = "";
      return stop(e);
    }
    if (wsAsk) {
      if (e.key === "Enter") removeWorkspace(wsAsk.wi);
      if (e.key === "Escape") wsAsk = null;
      return stop(e);
    }
    // FR-97: Esc = Full mode, never asked again (user decision 10 Nov 2026); Enter does nothing, a choice is a click
    if (askMode) {
      if (e.key === "Escape") setMode("full");
      return stop(e);
    }
    if (welcome && e.key === "Escape") {
      welcome = null;
      return stop(e);
    }
    // FR-103: Esc = Oke (mockup pen: one main button, Esc and a click outside do the same)
    if (whatsNew?.length && !whatsNewBlocked && e.key === "Escape") {
      dismissWhatsNew();
      return stop(e);
    }
    if (linkAsk) {
      if (e.key === "Enter") openLink();
      if (e.key === "Escape") linkAsk = "";
      return stop(e);
    }
    if (quitAsk) {
      if (e.key === "Enter") quitAll();
      if (e.key === "Escape") quitDlg = null;
      return stop(e);
    }
    // WKWebView eats the app key + Shift+Enter before the menu gets it
    if (!confirm && mod(e) && e.shiftKey && e.key === "Enter") {
      run("pane.zoom.toggle");
      return stop(e);
    }
    if (!confirm) return;
    if (e.key === "Enter") confirm.close.forEach((pane) => call("pane.close", { pane }).catch(() => {}));
    if (e.key === "Enter" || e.key === "Escape") confirm = null;
    stop(e);
  }

  function saveEdit() {
    if (!editing) return;
    const v = editing.value.trim().slice(0, 60);
    if (editing.kind === "pane") {
      // FR-3: unique names checked by the daemon; failure = old name stays
      const pane = +editing.id;
      editing = null;
      call("pane.rename", { pane, name: v.toLowerCase() })
        .then((r) => renamed(pane, r))
        .catch((e) => (renameError = e === "name_taken" ? tt("main.nameTaken", { name: v }) : tt("main.nameBad")));
      return;
    }
    if (editing.kind === "tab") {
      const t = wss.flatMap((w) => w.tabs).find((t) => t.id === editing!.id);
      if (t) t.title = v; // empty = back to the folder name
    } else {
      const w = wss.find((w) => w.id === editing!.id);
      if (w && v) w.name = v;
    }
    editing = null;
  }

  /// FR-37: the focused pane moves to a new tab in the same workspace
  function moveToNewTab() {
    if (!tab || panes(tab.tree).length < 2) return;
    const pane = tab.focus;
    const rest = remove(tab.tree, pane);
    if (!rest) return;
    tab.tree = rest;
    tab.focus = panes(rest)[0];
    ws.tabs.push({ id: uid(), title: "", tree: { pane }, focus: pane });
    at = { ws: at.ws, tab: ws.tabs.length - 1 };
    zoomed = false;
  }

  /// FR-101 varian B: one pointer drag for the helper rows and the strip chips: a ghost follows the cursor, `hit` says what
  /// the cursor is over (zone to highlight + what dropping does), Esc cancels, a real drag eats the click that follows.
  function pointerDrag(e: PointerEvent, label: string, hit: (m: PointerEvent) => { zone?: NonNullable<typeof paneDrag>["zone"]; drop?: () => void } | null, end?: () => void) {
    if (e.button !== 0) return;
    const [x0, y0] = [e.clientX, e.clientY];
    let ghost: HTMLElement | null = null;
    let moved = false;
    let esc = false;
    let drop: (() => void) | undefined;
    const move = (m: PointerEvent) => {
      if (esc || (!moved && Math.hypot(m.clientX - x0, m.clientY - y0) < 5)) return;
      moved = true;
      if (!ghost) {
        ghost = document.createElement("div");
        ghost.className = "dragghost panedrag";
        ghost.textContent = label;
        document.body.append(ghost);
      }
      Object.assign(ghost.style, { left: `${m.clientX + 12}px`, top: `${m.clientY + 12}px` });
      const r = hit(m);
      drop = r?.drop;
      paneDrag = { zone: r?.zone ?? null };
    };
    const key = (k: KeyboardEvent) => {
      if (k.key !== "Escape" || !moved) return;
      k.preventDefault();
      k.stopPropagation();
      esc = true;
      drop = undefined;
      ghost?.remove();
      paneDrag = null;
      end?.();
    };
    const up = () => {
      for (const [ev, fn] of [["pointermove", move], ["pointerup", up], ["pointercancel", up], ["keydown", key]] as const) window.removeEventListener(ev, fn as EventListener, true);
      ghost?.remove();
      paneDrag = null;
      end?.();
      if (!moved) return;
      const eat = (c: MouseEvent) => c.stopPropagation();
      window.addEventListener("click", eat, true);
      setTimeout(() => window.removeEventListener("click", eat, true), 0);
      drop?.();
    };
    window.addEventListener("pointermove", move, true);
    window.addEventListener("pointerup", up, true);
    window.addEventListener("pointercancel", up, true);
    window.addEventListener("keydown", key, true);
  }
  const inBox = (m: PointerEvent, g: DOMRect) => m.clientX >= g.left && m.clientX <= g.right && m.clientY >= g.top && m.clientY <= g.bottom;
  /// drag a helper row from the sidebar into the grid: the slot under the cursor lights up; full (4/4) = red zone, no drop
  function startHelperDrag(e: PointerEvent, w: Ws, wi: number, t: Tab) {
    const o = w.tabs.find((x) => x.id === t.parent);
    if (!o || (e.target as HTMLElement).closest(".x")) return;
    pointerDrag(e, meta[t.focus]?.name || title(t), (m) => {
      const g = box?.getBoundingClientRect();
      const cur = cleanGrid(o, w.tabs) ?? [o.id];
      if (!g || !inBox(m, g) || cur.includes(t.id)) return null;
      if (cur.length >= GRID_MAX) return { zone: { left: g.left, top: g.top, width: g.width, height: g.height, label: tt("grid.max"), bad: true } };
      const [fx, fy] = [(m.clientX - g.left) / g.width, (m.clientY - g.top) / g.height];
      const next = gridRects(cur.length + 1, o.gridRows, o.gridRatio);
      const j = Math.max(0, next.findIndex((r) => fx >= r.x && fx < r.x + r.w && fy >= r.y && fy < r.y + r.h));
      const r = next[j];
      return {
        zone: { left: g.left + r.x * g.width, top: g.top + r.y * g.height, width: r.w * g.width, height: r.h * g.height, label: tt("drag.intoGrid") },
        drop: () => {
          const ids = gridInsert(o, w.tabs, t.id, j);
          if (!ids) return;
          setGrid(o, ids);
          at = { ws: wi, tab: w.tabs.indexOf(o) };
        },
      };
    });
  }
  /// drag a chip in the grid strip to another chip's place
  function startChipDrag(e: PointerEvent, o: Tab, from: number) {
    if ((e.target as HTMLElement).closest(".gx")) return;
    e.preventDefault(); // no text selection while dragging
    const name = meta[gridTabs[from]?.focus]?.name || "pane";
    pointerDrag(e, name, (m) => {
      const j = +(document.elementFromPoint(m.clientX, m.clientY)?.closest<HTMLElement>("[data-chip]")?.dataset.chip ?? -1);
      chipDrag = { from, over: j };
      return j >= 0 && j !== from ? { drop: () => (o.grid = gridMove(o.grid!, from, j, false)) } : null;
    }, () => (chipDrag = null));
  }

  /// FR-37: drag a pane head (like Warp). Over another pane: left/right/top/bottom zone = split on that side, middle =
  /// swap places; over another tab in the sidebar = move to that tab. Esc = cancel. Same pointer pattern as `startDrag`.
  function startPaneDrag(e: PointerEvent, from: Tab, pane: number) {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    e.preventDefault(); // without this the drag also selects head and toolbar text
    const [x0, y0] = [e.clientX, e.clientY];
    const name = meta[pane]?.name ?? "pane";
    const sb = (e.currentTarget as HTMLElement).parentElement?.getBoundingClientRect();
    const gb = box?.getBoundingClientRect();
    const src = sb && gb ? { left: sb.left, top: sb.top, width: sb.width, height: sb.height, name, hint: { left: gb.left, top: gb.bottom - 76, width: gb.width } } : undefined;
    let ghost: HTMLElement | null = null;
    let esc = false;
    let drop: (() => void) | null = null;
    const move = (m: PointerEvent) => {
      if (esc || (!paneDrag && Math.hypot(m.clientX - x0, m.clientY - y0) < 5)) return;
      if (!ghost) {
        ghost = document.createElement("div");
        ghost.className = "dragghost panedrag";
        ghost.textContent = labels[pane] ? `${name} · ${labels[pane]}` : name;
        document.body.append(ghost);
      }
      Object.assign(ghost.style, { left: `${m.clientX + 12}px`, top: `${m.clientY + 12}px` });
      drop = null;
      let zone: NonNullable<typeof paneDrag>["zone"] = null;
      const row = document.elementFromPoint(m.clientX, m.clientY)?.closest<HTMLElement>(".tab[data-ti]");
      const g = box?.getBoundingClientRect();
      if (row) {
        const [wi, ti] = [+row.dataset.wi!, +row.dataset.ti!];
        const to = wss[wi]?.tabs[ti];
        if (to && to !== from) {
          const r = row.getBoundingClientRect();
          zone = { left: r.left, top: r.top, width: r.width, height: r.height, label: tt("drag.toTab") };
          drop = () => movePaneToTab(from, pane, to);
        }
      } else if (g && gridOwner?.grid?.includes(from.id)) {
        // FR-101 varian B: inside a grid only "swap places" is offered (no side splits)
        const [fx, fy] = [(m.clientX - g.left) / g.width, (m.clientY - g.top) / g.height];
        const [i, j] = [gridOwner.grid.indexOf(from.id), gridBox.findIndex((r) => fx >= r.x && fx < r.x + r.w && fy >= r.y && fy < r.y + r.h)];
        if (j >= 0 && j !== i) {
          const r = gridBox[j];
          zone = { left: g.left + r.x * g.width, top: g.top + r.y * g.height, width: r.w * g.width, height: r.h * g.height, label: tt("drag.swap") };
          const o = gridOwner;
          drop = () => (o.grid = gridMove(o.grid!, i, j, true));
        }
      } else if (g) {
        // target pane = the box in this tab holding the cursor (grid fractions)
        const [fx, fy] = [(m.clientX - g.left) / g.width, (m.clientY - g.top) / g.height];
        const hit = [...rects(from.tree)].find(([, r]) => fx >= r.x && fx < r.x + r.w && fy >= r.y && fy < r.y + r.h);
        if (hit && hit[0] !== pane) {
          const [target, r] = hit;
          const [L, T, W, H] = [g.left + r.x * g.width, g.top + r.y * g.height, r.w * g.width, r.h * g.height];
          const [u, v] = [(m.clientX - L) / W, (m.clientY - T) / H];
          // nearest side when within 25% of the edge; otherwise the middle
          const side = (
            [["left", u], ["right", 1 - u], ["up", v], ["down", 1 - v]] as [Arrow, number][]
          ).reduce((a, b) => (b[1] < a[1] ? b : a));
          if (side[1] < 0.25) {
            const s = side[0];
            const half = s === "left" || s === "right" ? { width: W / 2, height: H } : { width: W, height: H / 2 };
            zone = { left: s === "right" ? L + W / 2 : L, top: s === "down" ? T + H / 2 : T, ...half,
              label: tt("drag.into", { name }) };
            drop = () => (from.tree = place(from.tree, pane, target, s));
          } else {
            zone = { left: L, top: T, width: W, height: H, label: tt("drag.swap") };
            drop = () => (from.tree = swap(from.tree, pane, target));
          }
        }
      }
      paneDrag = { zone, src };
    };
    const key = (k: KeyboardEvent) => {
      if (k.key !== "Escape" || !paneDrag) return;
      k.preventDefault();
      k.stopPropagation();
      esc = true;
      stop();
      window.addEventListener("pointerup", up);
    };
    const stop = () => {
      window.removeEventListener("pointermove", move, true);
      window.removeEventListener("pointerup", up, true);
      window.removeEventListener("pointercancel", stop, true);
      window.removeEventListener("keydown", key, true);
      ghost?.remove();
      const d = paneDrag;
      paneDrag = null;
      return d;
    };
    const up = () => {
      const d = stop();
      window.removeEventListener("pointerup", up);
      if (!d && !esc) return;
      const eat = (c: MouseEvent) => c.stopPropagation();
      window.addEventListener("click", eat, true);
      setTimeout(() => window.removeEventListener("click", eat, true), 0);
      if (d && drop) {
        drop();
        if (from.tree && panes(from.tree).includes(pane)) from.focus = pane;
      }
    };
    window.addEventListener("pointermove", move, true);
    window.addEventListener("pointerup", up, true);
    window.addEventListener("pointercancel", stop, true);
    window.addEventListener("keydown", key, true);
  }

  /// FR-37: pane moves to another tab (split right of that tab's focused pane); the empty source tab closes.
  /// Different workspace = the daemon is told (access rules SEC-4/21, same as `moveTab`).
  function movePaneToTab(from: Tab, pane: number, to: Tab) {
    const rest = remove(from.tree, pane);
    const src = wss.findIndex((w) => w.tabs.includes(from));
    if (rest) {
      from.tree = rest;
      if (from.focus === pane) from.focus = panes(rest)[0];
    } else wss[src].tabs.splice(wss[src].tabs.indexOf(from), 1);
    to.tree = split(to.tree, to.focus, "row", pane);
    to.focus = pane;
    const wi = wss.findIndex((w) => w.tabs.includes(to));
    if (wi !== src && !dead[pane]) call("pane.workspace", { pane, workspace: wss[wi].id }).catch(() => {});
    at = { ws: wi, tab: wss[wi].tabs.indexOf(to) };
    zoomed = false;
  }

  /// FR-44: workspace = one project folder picked through a dialog; name = folder name (rename with a double click);
  /// its new tabs start in that folder
  async function addWorkspace() {
    const path = await invoke<string | null>("pick_folder");
    if (!path) return;
    const root = home(path);
    wss.push({ id: uid(), name: base(path).slice(0, 60) || "workspace", root, tabs: [], color: nextColor(wss) });
    await newTab(undefined, wss.length - 1);
  }

  /// FR-114: a workspace on a host starts in the host's home (no folder picker: it would show this Mac's folders)
  async function addHostWorkspace(host: string) {
    wss.push({ id: uid(), name: labelOf(host), root: "~", tabs: [], color: nextColor(wss), host });
    await newTab(undefined, wss.length - 1);
  }

  /// FR-114: sidebar groups, this Mac first (mockup 42); none while no host is added
  const hostGroups = $derived([{ key: "", name: tt("host.thisMac") }, ...hosts.map((h) => ({ key: h.name, name: hostLabel(h) }))]);
  /// the cut-host card on a pane; the sidebar has its own box
  const hostLine = (name: string) => {
    const st = hostShown(name);
    if (hostUpd[name]?.state === "wait") return tt("host.updWait");
    if (hostUpd[name]?.state === "busy") return tt("host.updBusy");
    if (st === "ok") return tt(hostOld(name) ? "host.hasUpd" : hostSide(hostVer[name] ?? "", appVer, false) === "newer_ok" ? "host.newerOk" : "host.on");
    if (st === "login") return tt("host.login");
    if (st === "outdated") return tt("host.outdated");
    if (st === "newer") return tt("host.newer");
    if (st === "connecting") return tt("host.connecting");
    if (st === "off") return tt("host.off");
    return tt("host.lostRetry", { s: Math.max(0, Math.ceil(((hostTry[name]?.at ?? now) - now) / 1000)) });
  };

  async function askRemoveWorkspace(wi: number) {
    if (wss.length < 2) return;
    const ids = withUnder(wss[wi].tabs.flatMap((t) => panes(t.tree))).filter((p) => !dead[p]);
    const infos = await Promise.all(ids.map((pane) => call("pane.info", { pane }).catch(() => ({}))));
    const busy = infos.filter((i: any) => i.busy).length;
    if (busy) wsAsk = { wi, busy };
    else removeWorkspace(wi);
  }

  function removeWorkspace(wi: number) {
    wsAsk = null;
    const ids = withUnder(wss[wi].tabs.flatMap((t) => panes(t.tree)));
    wss.splice(wi, 1);
    at = { ws: 0, tab: 0 };
    for (const p of ids) {
      if (dead[p]) delete dead[p];
      else call("pane.close", { pane: p }).catch(() => {});
      delete meta[p];
    }
  }

  /// FR-101 varian B: grid dividers move `gridRatio` (same feel as FR-37 `setRatio`); double click = 0.5
  function dragGrid(l: GridLine, e: PointerEvent) {
    const o = gridOwner;
    if (!o || !box) return;
    const b = box.getBoundingClientRect();
    const set = (v: number) => (o.gridRatio = { ...gridRatio(o.gridRatio), [l.axis]: gridRatio({ x: v, y: v })[l.axis] });
    const move = (m: PointerEvent) => set(l.axis === "x" ? (m.clientX - b.left) / b.width : (m.clientY - b.top) / b.height);
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    e.preventDefault();
  }

  function drag(d: Divider, e: PointerEvent) {
    if (!box) return;
    const b = box.getBoundingClientRect();
    const move = (m: PointerEvent) => {
      const x = d.dir === "row" ? (m.clientX - b.left) / b.width : (m.clientY - b.top) / b.height;
      const [start, size] = d.dir === "row" ? [d.rect.x, d.rect.w] : [d.rect.y, d.rect.h];
      if (tab) tab.tree = setRatio(tab.tree, d.path, (x - start) / size);
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    e.preventDefault();
  }

  const pct = (v: number) => `${v * 100}%`;

  /// layout.json content is untrusted: wrong shapes are dropped, the rest is used.
  function sanitize(saved: any): Ws[] {
    if (!Array.isArray(saved?.workspaces)) return [];
    const out: Ws[] = saved.workspaces
      .filter((w: any) => typeof w?.id === "string" && Array.isArray(w.tabs))
      .map((w: any) => ({
        id: w.id,
        name: String(w.name ?? "workspace").slice(0, 60),
        root: String(w.root ?? "~").slice(0, 500),
        collapsed: w.collapsed === true,
        // FR-44: block color; old workspaces without a color get one below (null = deliberately no color)
        color: COLORS.some((c) => c === w.color) ? w.color : w.color === null ? null : undefined,
        // FR-61: only valid account ids (checked again by the daemon when opening a pane)
        brief: typeof w.brief === "string" && w.brief.trim() ? w.brief.slice(0, 4000) : undefined,
        host: typeof w.host === "string" && hosts.some((h) => h.name === w.host) ? w.host : undefined,
        accounts: Object.fromEntries(Object.entries(w.accounts ?? {}).filter(([k, v]) => /^[a-z]+$/.test(k) && typeof v === "string" && /^[a-z0-9-]{1,32}$/.test(v))),
        tabs: w.tabs
          .filter((t: any) => typeof t?.id === "string" && valid(t.tree))
          .map((t: any) => ({
            id: t.id,
            title: String(t.title ?? "").slice(0, 60),
            tree: t.tree,
            focus: panes(t.tree).includes(t.focus) ? t.focus : panes(t.tree)[0],
            color: COLORS.some((c) => c === t.color) ? t.color : undefined,
            parent: typeof t.parent === "string" ? t.parent : undefined,
            opener: Number.isInteger(t.opener) ? t.opener : undefined,
            helpersOpen: typeof t.helpersOpen === "boolean" ? t.helpersOpen : undefined,
            grid: Array.isArray(t.grid) ? t.grid.filter((x: unknown) => typeof x === "string") : undefined,
            gridRows: t.gridRows === true ? true : undefined,
            gridRatio: t.gridRatio ? gridRatio(t.gridRatio) : undefined,
            pinned: t.pinned === true && typeof t.parent !== "string" ? true : undefined,
            mute: t.mute === -1 || (Number.isFinite(t.mute) && t.mute > Date.now()) ? t.mute : undefined,
          })),
      }));
    for (const w of out) for (const t of w.tabs) if (t.parent && !w.tabs.some((x) => x.id === t.parent && !x.parent)) t.parent = undefined;
    for (const w of out) for (const t of w.tabs) t.grid = t.parent ? undefined : cleanGrid(t, w.tabs);
    for (const w of out) if (w.color === undefined) w.color = nextColor(out);
    return out;
  }

  /// FR-45 restore; FR-43 first open
  async function restore() {
    boot = (await call("daemon.info")).boot;
    const saved = await call("layout.load");
    const alive = new Set<number>(await call("pane.list"));
    hosts = cleanHosts(saved?.hosts);
    hostsStart = saved?.hosts_start !== false;
    quitHosts = saved?.quit_hosts;
    const restored = sanitize(saved);
    if (restored.length) {
      const sameBoot = saved.boot === boot;
      const oldMeta: Record<string, Meta> = saved.panes ?? {};
      let next = -1;
      for (const w of restored)
        for (const t of w.tabs)
          for (const p of panes(t.tree)) {
            // FR-114: a host pane outlives this Mac's daemon; connectHost decides whether it's still there
            if (hostOf(p)) {
              meta[p] = oldMeta[p] ?? { profile: "shell", cwd: null, agent: "", name: "" };
              continue;
            }
            if (sameBoot && alive.has(p)) {
              meta[p] = oldMeta[p] ?? { profile: "shell", cwd: null, agent: "", name: "" };
              alive.delete(p);
              continue;
            }
            // ids from another run can clash with new ids: dead panes are always negative
            const id = next--;
            t.tree = replace(t.tree, p, id);
            if (t.focus === p) t.focus = id;
            // a pane still dead in the saved layout (negative id) never ran in saved.boot: its history stays where `from` points
            const from = p < 0 && oldMeta[p]?.from ? oldMeta[p].from : { boot: saved.boot, pane: p };
            meta[id] = { ...(oldMeta[p] ?? { profile: "shell", cwd: null, agent: "", name: "" }), from };
            dead[id] = true;
          }
      wss = restored;
      // FR-107: a shell hidden under a structured pane stays hidden while both live; otherwise the link goes (the shell shows as a tab)
      for (const [k, m] of Object.entries(meta)) {
        if (m.under === undefined) continue;
        const u = m.under;
        if (sameBoot && !dead[+k] && typeof u === "number" && alive.has(u) && oldMeta[u]) (meta[u] = oldMeta[u]), alive.delete(u);
        else delete m.under;
      }
      // layout.json is untrusted: the FR-56 card stays, its resume command only when it matches a daemon-made shape
      for (const m of Object.values(meta)) if (m.ended) m.ended = { resume: safeResume(m.ended.resume) };
      // FR-45: dead panes are replaced by new shells right away (negative id first so it doesn't clash with new run ids)
      for (const d of Object.keys(dead).map(Number)) await restart(d, true);
      // live panes not in the layout (e.g. the layout failed to save) still show
      for (const p of alive) wss[0].tabs.push({ id: uid(), title: "", tree: { pane: p }, focus: p });
      const a = saved.at ?? {};
      at = wss[a.ws]?.tabs[a.tab] ? { ws: a.ws, tab: a.tab } : { ws: 0, tab: 0 };
      if (saved.folded === true) sidebar = false;
      if (typeof saved.side === "number") sideW = Math.min(480, Math.max(SIDE_MIN, saved.side));
      ({ size: sideSize, show: sideShow } = sideOf(saved));
      if (typeof saved.panel === "number") panelW = Math.min(1600, Math.max(320, saved.panel));
      connectHosts();
      return;
    }
    wss = [{ id: uid(), name: "default", root: "~", tabs: [], color: FIRST }];
    const ids = [...alive];
    if (ids.length) for (const p of ids) wss[0].tabs.push({ id: uid(), title: "", tree: { pane: p }, focus: p });
    else await newTab(undefined, 0);
    at = { ws: 0, tab: 0 };
    freshInstall = true; // FR-103: this is the "new install" the welcome card below belongs to
    connectHosts(); // a layout without a workspace can still name hosts
    welcome = await call("agents.detect", {}).catch(() => []);
  }
  function connectHosts() {
    for (const h of hosts) h.off || !hostsStart ? (hostState[h.name] = "off") : void connectHost(h);
  }

  /// FR-114: connect (or reconnect) a host. Its panes in the layout that the host no longer has close like exited
  /// panes; the ones it still has attach again; the ones the layout lost show in the host's workspace.
  async function connectHost(h: Host, user = true) {
    if (hostState[h.name] === "connecting" || h.off) return;
    hostState[h.name] = "connecting";
    try {
      // SEC-44: `user` false = the reconnect timer; true = the person asked, so a refused Keychain read may be retried
      await invoke("host_connect", { name: h.name, slot: h.slot, bin: h.bin ?? null, user });
      const ids: number[] = await call("pane.list", {}, h.name);
      // switched off while it was still connecting
      if (hosts.find((x) => x.name === h.name)?.off) return void invoke("host_disconnect", { name: h.name }).catch(() => {});
      hostState[h.name] = "ok";
      loadShared(h.name);
      loadReview(h.name);
      delete hostTry[h.name];
      hostVer[h.name] = String((await call("daemon.info", {}, h.name).catch(() => null))?.daemon ?? "");
      tgHosts[h.name] = await call("telegram.status", {}, h.name).catch(() => null);
      void tellHere();
      setConsoles(h.name, await call("console.status", {}, h.name).catch(() => null));
      const mine = wss.flatMap((w) => w.tabs.flatMap((t) => panes(t.tree))).filter((p) => slotOf(p) === h.slot);
      // FR-125: a host older than this answers unknown_method: then it has no sleepers
      const sleepers = cleanSleepers((await call("host.panes", {}, h.name).catch(() => null))?.asleep);
      const placed = placeSleepers(h.slot, mine.map((p) => ({ pane: p, hist: meta[p]?.hist })), ids, sleepers);
      for (const p of mine) {
        if (!ids.includes(p)) continue;
        if (asleep[p]) delete asleep[p], delete dead[p];
        tiles[p]?.reattach();
      }
      for (const p of placed.gone) delete asleep[p], onexit(p);
      const extra = ids.filter((p) => !mine.includes(p));
      if (!extra.length && !placed.keep.length && !placed.extra.length) return;
      // opened elsewhere (another device, the phone): without its record a pane shows no status and its tab closes on sleep
      const infos = await Promise.all(extra.map((pane) => call("pane.info", { pane }).catch(() => null)));
      let w = wss.find((x) => x.host === h.name);
      if (!w) wss.push((w = { id: uid(), name: hostLabel(h), root: "~", tabs: [], color: nextColor(wss), host: h.name }));
      extra.forEach((p, i) => {
        const r = infos[i];
        meta[p] = { profile: r?.profile || r?.agent || "shell", cwd: r?.cwd ?? null, agent: r?.agent ?? "", name: r?.pane_name ?? "", session: r?.session ?? undefined, hist: r?.hist };
        w.tabs.push({ id: uid(), title: "", tree: { pane: p }, focus: p });
      });
      for (const { pane, rec } of [...placed.keep, ...placed.extra]) {
        meta[pane] = { ...(meta[pane] ?? {}), profile: rec.profile, agent: rec.agent, name: rec.name, cwd: rec.cwd, session: rec.session, hist: rec.key, status: undefined };
        asleep[pane] = rec;
        dead[pane] = true;
      }
      for (const { pane } of placed.extra) w.tabs.push({ id: uid(), title: "", tree: { pane }, focus: pane });
    } catch (e) {
      const why = errText(e);
      if (hosts.find((x) => x.name === h.name)?.off) return;
      // SEC-44: the pairing key is in the Keychain but the read was refused; stay put with a clear message and a manual
      // retry, never auto-poll (that re-raised the password dialog on a timer)
      if (why.includes("pair_locked")) {
        hostState[h.name] = "locked";
        delete hostTry[h.name];
        return;
      }
      hostState[h.name] = why.includes("host_outdated") ? "outdated" : "lost";
      // TECH 79.4: the protocol differs. Whose turn it is to update comes from the version over there
      if (String(e).includes("version_mismatch")) {
        const ver = parseHostVersion(String((await invoke<{ version?: string }>("host_check", { name: h.name }).catch(() => null))?.version ?? ""));
        hostVer[h.name] = ver;
        hostState[h.name] = hostSide(ver, appVer, true) === "newer" ? "newer" : "outdated";
        if (hostState[h.name] === "newer" && hostNewerSeen !== h.name + ver) {
          hostNewerSeen = h.name + ver;
          hostNewerAsk = h.name;
        }
      }
      const n = (hostTry[h.name]?.n ?? -1) + 1;
      hostTry[h.name] = { n, at: Date.now() + retryIn(n) * 1000, why };
    }
  }

  /// FR-125: the host's RAM guard. `ram_tight` = more agents than the machine carries comfortably: the user is told
  /// and may go on (`over`); cancel and `ram_full` (the hard limit) end as that error for the caller.
  let ramAsk = $state<{ host: string; go: (yes: boolean) => void } | null>(null);
  async function ramGuarded<T>(host: string | undefined, run: (over: { over?: boolean }) => Promise<T>): Promise<T> {
    try {
      return await run({});
    } catch (e) {
      if (!host || !String(e).includes("ram_tight")) {
        if (String(e).includes("ram_full")) say(tt("host.ramFull", { host: labelOf(host ?? "") }));
        throw e;
      }
      const yes = await new Promise<boolean>((go) => (ramAsk = { host, go }));
      ramAsk = null;
      if (!yes) throw e;
      return await run({ over: true });
    }
  }

  /// FR-125: start a sleeping host pane again: same history, name, folder and agent session, in the same tab.
  /// `fresh` = the host has no session id for its agent and the user chose a new session.
  async function wakePane(old: number, fresh = false) {
    const [rec, h] = [asleep[old], hostOf(old)];
    if (!rec || !h || waking[old] === "") return;
    waking[old] = "";
    try {
      const r = await ramGuarded(h.name, (over) => call("host.wake", { key: rec.key, fresh, ...over }, h.name));
      meta[r.pane] = { ...meta[old], name: r.name, aliases: r.aliases, hist: r.hist, saver: r.saver === true, sig: sig(rec.profile) };
      for (const w of wss)
        for (const t of w.tabs)
          if (panes(t.tree).includes(old)) {
            t.tree = replace(t.tree, old, r.pane);
            if (t.focus === old) t.focus = r.pane;
          }
      delete meta[old];
      delete asleep[old];
      delete dead[old];
      delete waking[old];
    } catch (e) {
      waking[old] = errText(e);
    }
  }

  /// FR-125: put a live host pane to sleep: its memory is freed on the host, its tab stays with Wake
  function slept(pane: number, rec: Sleeper) {
    asleep[pane] = rec;
    dead[pane] = true;
    if (meta[pane]) meta[pane].status = undefined;
  }
  async function sleepPane(pane: number) {
    const h = hostOf(pane);
    if (!h || asleep[pane] || dead[pane]) return;
    try {
      const { key } = await call("host.sleep", { pane }, h.name);
      const rec = cleanSleepers((await call("host.panes", {}, h.name)).asleep).find((x) => x.key === key);
      if (!rec) return;
      slept(pane, rec);
    } catch (e) {
      say(errText(e));
    }
  }

  /// FR-125: drop a sleeping pane from the host's list too, or it would come back at the next connect
  async function forgetSleeper(pane: number) {
    const [rec, h] = [asleep[pane], hostOf(pane)];
    if (rec && h) await call("host.forget", { key: rec.key }, h.name).catch(() => {});
    delete asleep[pane];
    delete waking[pane];
    onexit(pane);
  }

  /// FR-114: ssh dropped. The panes keep running on the host; tries again by itself (poll), or now from the card.
  function hostLost(name: string) {
    sharedAll = { ...sharedAll, [name]: {} };
    reviewAll = { ...reviewAll, [name]: [] };
    if (!hosts.some((h) => h.name === name) || hostState[name] === "off") return;
    hostState[name] = "lost";
    hostTry[name] = { n: 0, at: Date.now() + retryIn(0) * 1000, why: hostTry[name]?.why ?? "" };
  }

  /// FR-114: ssh needs a human once (host key, password): a plain terminal on this Mac answers it, then "check again"
  async function hostTerminal(cmd: string) {
    hostAsk = false;
    const wi = Math.max(0, wss.findIndex((w) => !w.host));
    const id = await newTab(undefined, wi);
    toShell(id, cmd, true);
  }

  /// FR-114: paired through the dialog (HostDialog): saved with a new slot, then connected
  function addHost(name: string, bin?: string, label = "") {
    if (!hosts.some((h) => h.name === name)) hosts.push(bin ? { name, bin, slot: nextSlot(hosts) } : { name, slot: nextSlot(hosts) });
    if (label.trim()) renameHost(name, label);
    void connectHost(hosts.find((h) => h.name === name)!);
  }

  /// FR-114 (9): off = saved but not connected, its panes keep running there
  async function setHostOff(name: string, off: boolean) {
    const h = hosts.find((x) => x.name === name);
    if (!h) return;
    if (!off) {
      delete h.off;
      return void connectHost(h);
    }
    h.off = true;
    hostState[name] = "off";
    delete hostTry[name];
    delete hostUpd[name];
    delete consoles[name];
    await invoke("host_disconnect", { name }).catch(() => {});
  }
  function renameHost(name: string, to: string) {
    const h = hosts.find((x) => x.name === name);
    const label = cleanLabel(to);
    if (h) label && label !== name ? (h.label = label) : delete h.label;
  }

  /// FR-114: forget a host. `host_forget` takes this Mac's pair off the host while connected, then drops the Keychain
  /// keys; the host's panes keep running there until stopped.
  async function removeHost(name: string) {
    if (!hosts.some((x) => x.name === name)) return;
    await invoke("host_forget", { name }).catch(() => {});
    await invoke("host_disconnect", { name }).catch(() => {});
    for (const w of wss) if (w.host === name) for (const t of [...w.tabs]) for (const p of panes(t.tree)) delete asleep[p], onexit(p);
    wss = wss.filter((w) => w.host !== name || w.tabs.length);
    hosts = hosts.filter((x) => x.name !== name);
    delete hostState[name];
    delete hostTry[name];
  }

  // FR-65, FR-99 P2: "Butuh lu" = every pane needing permission, the message cards waiting for a human, and a harness run
  // stopped at a gate. Order and sentences live in lib/attention.ts (tested without the app).
  $effect(() => {
    for (const p of Object.keys(meta).map(Number)) {
      if (meta[p]?.status === "blocked") blockedAt[p] ??= Date.now();
      else if (blockedAt[p]) delete blockedAt[p];
      if (stat(p) === "approve") approveAt[p] ??= Date.now();
      else if (approveAt[p]) delete approveAt[p];
    }
  });
  /// FR-99 P2: what each blocked pane's dialog asks, one call for all of them (same reader as the Telegram card). Polled
  /// while anything is blocked so a dialog that got answered on its own screen makes the bar and the strip row disappear.
  type Dialog = { waiting?: boolean; password?: boolean; ask?: string; why?: string; question?: string; trust?: boolean; seq?: number; options?: { key: string; label: string }[] };
  let dialogs = $state<Record<number, Dialog>>({});
  const blockedSig = $derived(
    Object.keys(meta).map(Number).filter((p) => !dead[p] && meta[p]?.status === "blocked").sort((a, b) => a - b).join(","),
  );
  $effect(() => {
    const sig = blockedSig;
    const lang = i18n.lang; // buttons carry the app's words ("Izinkan"/"Allow")
    if (!sig) return void (dialogs = {});
    let stop = false;
    const read = () =>
      call("pane.dialogs", { panes: sig.split(",").map(Number), lang })
        .then((r) => !stop && r?.panes && (dialogs = r.panes))
        .catch(() => {});
    read();
    const timer = setInterval(read, 2000);
    return () => {
      stop = true;
      clearInterval(timer);
    };
  });
  /// blocked pane → the strip's kind: FR-84's reason wins, a plain shell asking for a password is its own kind
  const paneNeedKind = (p: number): PaneNeed["kind"] => {
    if (dialogs[p]?.password) return "password";
    const k = blockedKindOf(p);
    if (k === "answer") return "answer";
    return meta[p]?.reason && waitingReasonKey(meta[p].reason) === "reason.trust" ? "trust" : "permission";
  };
  const byName = (n: string) => Object.keys(meta).map(Number).find((p) => meta[p]?.name === n);
  /// first time the UI saw a run at its gate: the strip orders gates by it (the daemon's snapshot has no gate time)
  let gateSince = $state<Record<string, number>>({});
  $effect(() => {
    for (const [id, s] of Object.entries(runs)) if (s.state === "gate") gateSince[id] ??= Date.now();
  });
  const needList = $derived.by(() => {
    const panes: PaneNeed[] = blockedSig
      ? blockedSig.split(",").map(Number).map((p) => ({ pane: p, kind: paneNeedKind(p), at: blockedAt[p] ?? now, ask: dialogs[p]?.ask, question: dialogs[p]?.question }))
      : [];
    // FR-125: a host agent cut off mid-turn waits for the user to wake it and check its work
    for (const [p, rec] of Object.entries(asleep)) if (rec.state === "keputus") panes.push({ pane: +p, kind: "cut", at: rec.since * 1000 || now });
    const messages: MsgNeed[] = (msgData?.pending ?? []).map((m: any) => ({ id: m.id, at: (m.at ?? 0) * 1000, from: m.from, to: m.to, pane: byName(m.to) ?? null }));
    const opens: OpenNeed[] = (msgData?.opens ?? []).map((o: any) => ({ id: o.id, at: (o.at ?? 0) * 1000, from: o.from, to: agentName(o.profile), pane: o.from_pane ?? null }));
    const held: HeldNeed[] = (msgData?.held ?? []).map((m: any) => ({ id: m.id, at: (m.at ?? 0) * 1000, from: m.from, to: m.to }));
    const replies: ReplyNeed[] = (msgData?.reply_pending ?? []).map((m: any) => ({ id: m.id, at: (m.at ?? 0) * 1000, from: m.from, to: m.to, pane: byName(m.to) ?? null, queued: !!m.queued }));
    const stuck: StuckNeed[] = (msgData?.stuck ?? []).map((m: any) => ({ id: m.id, at: (m.at ?? 0) * 1000, to: m.to, pane: m.pane ?? null }));
    const gates: GateNeed[] = Object.entries(runs)
      .filter(([, s]) => s.state === "gate")
      .map(([id, s]) => ({
        run: s.run,
        ws: Math.max(0, wss.findIndex((w) => w.id === id)),
        at: gateSince[id] ?? now,
        ship: !!s.steps[s.gate ?? 0]?.human,
        name: s.name,
      }));
    return needRows({ panes, messages, opens, replies, stuck, held, gates, simple });
  });
  /// the strip's panes in order: ⌘⇧U and the row click use the same list
  const queue = $derived(needPanes(needList).map((p) => ({ p })));
  const ago = (ms: number) => {
    const s = Math.max(0, Math.round(ms / 1000));
    return s < 60 ? tt("tile.secs", { n: s }) : s < 3600 ? tt("tile.mins", { n: Math.floor(s / 60) }) : tt("tile.hours", { n: Math.floor(s / 3600) });
  };
  /// Sederhana hides the automatic `shell-N` (an engine name): a pane a person renamed keeps its name
  const paneLabel = (p: number) => {
    const n = meta[p]?.name ?? "";
    return simple && /^shell-\d+$/.test(n) ? agentName(meta[p]?.profile) || n : n;
  };
  /// FR-105: the pane code (`shell-9`, the address `gembala send` and `@shell-9` use) whenever Sederhana shows a
  /// profile name in its place; "" when the label already is the code, so it is drawn once and never twice
  const paneCode = (p: number) => {
    const n = meta[p]?.name ?? "";
    return n && n !== paneLabel(p) ? n : "";
  };
  /// the profile's display name ("Claude Code", "Codex", "Oh My Pi"…), used by the strip and the cards
  const agentName = (id: string | undefined) => (id ? (cfg?.values.profiles.find((p) => p.id === id)?.name ?? id) : "");
  /// a blocked pane's agent, for the icon and the sentence
  function needAgent(r: NeedRow) {
    return r.pane == null ? "" : agentOf(r.pane) || meta[r.pane]?.agent || "";
  }
  /// the icon of a row: the sender's agent for a message row (the receiver's own icon is the pane it lands in)
  function needIcon(r: NeedRow) {
    if (r.kind === "message" || r.kind === "open" || r.kind === "reply" || r.kind === "held") {
      const p = byName(r.params.from);
      return p == null ? "" : agentOf(p) || meta[p]?.agent || "";
    }
    return needAgent(r);
  }
  /// dot color of a strip row: the same colors as the bell (FR-87), so one kind looks the same everywhere
  const dotOf = (k: NeedRow["kind"]) => (k === "password" ? "password" : k === "answer" ? "answer" : k === "message" || k === "open" || k === "reply" || k === "stuck" || k === "held" || k === "gate" || k === "ship" ? "approve" : "permission");
  /// who asks, before the sentence ("claude-13 asks to edit"); a message row already names its sender in the title
  function needWho(r: NeedRow) {
    if (r.pane == null || r.kind === "message" || r.kind === "open" || r.kind === "reply" || r.kind === "held" || r.kind === "stuck") return "";
    const who = simple ? agentName(meta[r.pane]?.profile) : (meta[r.pane]?.name ?? "");
    return who === needTitle(r) ? "" : who;
  }
  /// the bold first line: what the tab is called; a gate is the run's name
  function needTitle(r: NeedRow) {
    if (r.kind === "message" || r.kind === "open" || r.kind === "reply" || r.kind === "held") {
      if (simple) return whoOf(r.params.from);
      return r.kind === "message" || r.kind === "held" ? `${r.params.from} → ${r.params.to}` : r.params.from;
    }
    if (r.pane == null) return simple ? (r.params.name ?? "") : `Harness · ${r.params.name ?? ""}`;
    const m = meta[r.pane];
    const tabT = tabOf(r.pane);
    // the agent's own task label (FR-69), else a tab name a person gave it
    const task = labels[r.pane] || tabT?.title || "";
    if (task) return task;
    if (!simple) return m?.name ?? "";
    return m?.agent === "shell" ? tt("need.terminal") : agentName(m?.profile) || needAgent(r);
  }
  /// second line (Lengkap only): which workspace the row lives in, when there's more than one
  function needSub(r: NeedRow) {
    if (r.pane == null || simple || wss.length < 2) return "";
    const t = tabOf(r.pane);
    return (t && wss.find((w) => w.tabs.includes(t))?.name) || "";
  }
  /// row params for the screen: pane names are engine words, so Sederhana gets "OpenCode · Migrasi API" instead
  function rowParams(r: NeedRow) {
    if (!simple) return r.params;
    const p = { ...r.params };
    if (p.from) p.from = whoOf(p.from);
    if (p.to) p.to = whoOf(p.to);
    return p;
  }
  /// FR-99 P2 (A1 no 32): rows waiting inside one workspace (a card sits in its pane's workspace, a gate in the run's)
  function needCountIn(wi: number) {
    const ids = new Set((wss[wi]?.tabs ?? []).map((t) => t.id));
    return needList.filter((r) => (r.pane == null ? r.ws === wi : ids.has(tabOf(r.pane)?.id ?? ""))).length;
  }
  /// click a strip row: a pane/its card, or the flow view of the run at its gate
  function goNeed(r: NeedRow) {
    if (r.pane != null && meta[r.pane] && !dead[r.pane]) return jumpTo(r.pane);
    // FR-90: a card held by a restart lives in the message drawer
    if (r.kind === "held") return void openDrawer("msgs", false);
    // only a harness row has somewhere else to go; a card whose pane is gone has no jump target
    if (r.kind !== "gate" && r.kind !== "ship") return;
    // the gate row has no pane: open that workspace's flow, where the gate card and its button live
    at = { ws: r.ws, tab: at.ws === r.ws ? at.tab : 0 };
    flow = true;
  }
  /// FR-106: "Kirim sekarang" on a stuck reply; what could not go now is said in a line, the strip row stays until it does
  async function sendNow(r: NeedRow) {
    // TECH 43: the message sits in the agent's prompt without its Enter
    if (r.kind === "stuck") {
      const res = await call("msg.enter_now", { pane: r.pane }).catch((e) => ({ error: String(e) }));
      if (res?.error) say(errText(res.error));
      return void refreshMsgs();
    }
    const res = await call("msg.send_now", { id: r.msgId }).catch((e) => ({ error: String(e) }));
    if (res?.error) say(errText(res.error));
    else if (res?.result !== "delivered") say(tt("need.reply.later", { why: tOr(`msg.reason.${res?.reason}`, res?.reason ?? "") }));
    refreshMsgs();
  }
  let barError = $state<Record<number, string>>({});
  let answerText = $state<Record<number, string>>({});
  let cardPick = $state<Record<number, string>>({});
  /// FR-99 P2: the bar shows only while the pane waits and its dialog is readable; the switch in Pengaturan turns it off
  /// without touching the strip, the bell, the banner or Telegram (mockup section 2).
  const barShown = (p: number) => cfg?.values.notify.permission_bar !== false && !dead[p] && meta[p]?.status === "blocked" && dialogs[p]?.waiting !== false;
  /// who is asking, in the profile's display name ("Codex", "Oh My Pi"…); a typed agent has no profile of its own
  function barWho(p: number) {
    const m = meta[p];
    const id = agentOf(p) || (AGENTS.includes(m?.busy ?? "") ? m?.busy : "") || m?.profile || "";
    return agentName(id) || m?.name || "";
  }
  /// a button says what it does; the dialog's number stays out of the label (the key hint in Lengkap shows what is typed)
  const barLabel = (o: { key: string; label: string }) => o.label.replace(/^\d+\.\s*/, "");
  const keyHint = (k: string) => (k === "once" ? "Enter" : k === "always" ? "→ Enter" : k === "esc" ? "Esc" : k);
  /// FR-99 P2: answer a dialog from the bar. The daemon re-reads it (same path as the bot); `sent:false` = it's gone.
  async function answerPane(pane: number, key?: string, text?: string) {
    const seq = dialogs[pane]?.seq; // SEC-28: the daemon refuses an answer meant for a dialog that is gone
    const r = await call("pane.answer", text ? { pane, text, seq } : { pane, key, seq }).catch((e) => ({ error: String(e) }));
    delete dialogs[pane]; // answered or gone: the bar goes away either way, the poll confirms on its next tick
    if (r?.error) return void (barError[pane] = errText(r.error));
    delete barError[pane];
    if (r?.sent && text) delete answerText[pane];
  }
  /// FR-65: go to that tab and pane (click a queue row, Cmd+Shift+U)
  // FR-77 (H5, pen 20/21): Atur pakai AI. A visible agent tab gets the brief; the agent writes only the draft file,
  // checked here every 3 s until it exists; the review and Approve live in Settings › Harness
  let aiDrafts = $state<AiDraft[]>([]);
  let aiOpen = $state<string | null>(null); // palette / section header: Settings opens on Atur pakai AI
  async function startAi(r: AiAsk) {
    settingsOpen = false;
    aiOpen = null;
    // AGENTS.md / CLAUDE.md: the agent works in the workspace folder, where the file lives
    // pen 180: the model picked under "Dirumusin pakai" goes on the launch (pane.create checks it)
    const pane = await newTab(r.profile, at.ws, undefined, { ...(r.target === "agent" ? { cwd: wss[at.ws]?.root } : {}), model: r.model || undefined }).catch(() => 0);
    if (!pane) return;
    const t = wss[at.ws]?.tabs[at.tab];
    if (t) t.title = tt("hn.aiTab");
    if (r.target === "agent") {
      const ok = await call("agent_file.brief", { pane, file: r.file, ask: r.ask }).then((x) => !x?.error, () => false);
      if (ok) say(tt("hn.agentAsked", { file: r.file }));
      return;
    }
    const kind = r.target === "config" ? "config" : "recipe";
    const d = await call(`${kind === "config" ? "config" : "recipe"}.draft_new`, { pane, id: r.id, ask: r.ask, section: r.section }).catch(() => null);
    if (d?.draft) aiDrafts.push({ kind, draft: d.draft, id: r.id, ask: r.ask, pane, who: `${cfg?.values.profiles.find((p) => p.id === r.profile)?.name ?? r.profile} · ${meta[pane]?.name ?? ""}` });
  }
  $effect(() => {
    if (!aiDrafts.some((d) => !d.ready)) return;
    const timer = setInterval(async () => {
      for (const d of aiDrafts.filter((x) => !x.ready)) {
        const r = await call(d.kind === "config" ? "config.draft_get" : "recipe.draft_get", { draft: d.draft, id: d.id }).catch(() => null);
        if (r?.exists) (d.ready = true), say(tt("hn.draftReady", { id: d.id }));
      }
    }, 3000);
    return () => clearInterval(timer);
  });

  function jumpTo(p: number) {
    for (const [wi, w] of wss.entries())
      for (const [ti, t] of w.tabs.entries())
        if (panes(t.tree).includes(p)) {
          at = { ws: wi, tab: ti };
          t.focus = p;
          zoomed = false;
        }
  }
  const tabOf = (p: number) => wss.flatMap((w) => w.tabs).find((t) => panes(t.tree).includes(p));
  /// FR-129 (6) "Suruh <agent> benerin": the agent next to this shell — in its tab, else its owner tab or a helper of it
  function fixerOf(p: number): number | undefined {
    const t = tabOf(p);
    const w = t && wss.find((w) => w.tabs.includes(t));
    if (!t || !w) return undefined;
    const near = [t, ...w.tabs.filter((x) => x.id === t.parent || x.parent === (t.parent ?? t.id))];
    return near.flatMap((x) => [x.focus, ...panes(x.tree)]).find((q) => q !== p && !dead[q] && !meta[q]?.kind && paneAgent(q));
  }
  /// fills the agent's Rich Input with the command and its last output; the person reads it and sends it (not sent here)
  async function askFix(p: number, text: string) {
    const to = fixerOf(p);
    if (to === undefined) return;
    jumpTo(to);
    // never drop a draft: the same pane's goes first, another pane's is kept for when its Rich Input opens again
    if (rich?.pane === to) rich.text = rich.text.trim() ? `${rich.text}\n\n${text}` : text;
    else {
      if (rich && (rich.text.trim() || rich.files?.length)) richKept[rich.pane] = rich;
      rich = { pane: to, text };
    }
    await tick();
    document.querySelector<HTMLTextAreaElement>(".rich textarea")?.focus();
  }

  // FR-40, FR-87: the done mark goes away once that pane is seen (agent or shell) — every pane on screen, so a split
  // next to the focused pane doesn't keep the Dock badge up either
  $effect(() => {
    for (const p of tab ? panes(tab.tree) : []) if (onScreen(p) && meta[p]?.status === "done" && !meta[p]?.waitingShell && !ack[p]) ack[p] = true;
  });

  // FR-55: the toolbar of the newly focused pane is refreshed (no git polling)
  $effect(() => {
    if (tab?.focus) refreshGit(tab.focus);
  });
  // FR-116: git in the workspace head: every workspace once after the restore, then the one that gets focus
  $effect(() => {
    const w = wss[at.ws];
    if (restored) untrack(() => (Object.keys(wsGitAt).length ? [w] : wss).forEach((x) => refreshWsGit(x)));
  });

  // FR-40: Dock badge and Dock bounce only while the window isn't being looked at
  let seen = $state(document.hasFocus());
  // FR-55: content and order of toolbar chips from [toolbar]
  const toolbar = $derived(cfg?.values.toolbar ?? { left: ["attach", "diff", "rich_input"], right: ["cwd", "branch", "settings"] });
  const notify = $derived(cfg?.values.notify ?? { on_blocked: true, on_done: true, long_command_secs: 30, sound: true });

  /// FR-40 / FR-87 (TECH 27): every notification goes through here. The bell always records; the banner follows the rules
  /// in lib/notice.ts (one per pane, no repeat inside 60 s, several "done" merged, withdrawn once answered) and only shows
  /// while the window isn't being looked at. Content is pane name · agent, kind · Workspace › Tab, action: no task label,
  /// no screen content, no message (SEC-33). Clicking a banner = go to that pane (`notify-click` from the plugin's
  /// `on_action`, notification id = pane id); normal window focus (Cmd+Tab) doesn't move panes.
  /// `detail` = FR-84 reason shown only in the app; `force` skips the switches and `bell: false` skips the bell (harness
  /// banners keep their own switches, FR-74).
  const nst = newState();
  function notice(pane: number | undefined, kind: NoticeKind, o: { detail?: string; force?: boolean; bell?: boolean; run?: string } = {}) {
    const m = pane === undefined ? undefined : meta[pane];
    if (m && pane !== undefined && o.bell !== false) note(pane, kind, o.detail);
    // FR-129 (3): Diemin = this app only (Telegram and the phone still get it from the daemon)
    const qt = pane === undefined ? undefined : tabOf(pane);
    if (qt && muted(wss.flatMap((w) => w.tabs).find((x) => x.id === (qt.parent ?? qt.id)) ?? qt, Date.now())) return;
    if (seen || (!o.force && !enabled(kind, notify))) return;
    if (m && cfg?.values.profiles.find((p) => p.id === m.profile)?.notify === false && !o.force) return;
    const t = pane === undefined ? undefined : tabOf(pane);
    const w = t && wss.find((w) => w.tabs.includes(t));
    // SEC-33: the tab name only when a person gave it (`t.title`); `title()` falls back to the agent's task label (FR-69)
    const at = whereOf(w?.name ?? "", t?.title ?? "");
    const agent = pane === undefined ? "" : agentLabel(pane);
    const title = m ? tt("notice.title", { name: m.name || m.profile, agent }) : (o.run ?? "Gembala");
    const what = tt(wordKey(kind));
    const e: NoticeEvent = {
      pane: pane ?? 0,
      kind,
      now: Date.now(),
      title,
      body: `${at ? tt("notice.body", { what, where: at }) : what}\n${tt(actKey(kind))}`,
      sound: soundOn(kind, notify),
      merged: (n) => ({ title: tt("notice.merged", { n }), body: `${at}${at ? "\n" : ""}${tt("notice.mergedAct")}` }),
    };
    const p = plan(nst, e);
    if (!p.show) return;
    if (p.show.bounce) invoke("attention").catch(() => {}); // the Dock bounces only when action is needed
    invoke("notify_pane", { title: p.show.title, body: p.show.body, sound: p.show.sound, pane: p.show.pane || undefined, replace: p.remove }).catch(() => {});
  }
  /// FR-87: a card waiting for your OK (kiriman antar agent, Buka dan kirim) or a message that was refused or expired.
  /// `msg.event` carries pane names, not ids (names are unique, FR-79); a name that matches no pane = no banner.
  function onMsgEvent(ev: { kind?: string; reason?: string | null; msg?: { from?: string; to?: string } } | undefined) {
    if (!ev) return;
    const named = (n?: string) => Object.entries(meta).find(([p, m]) => n && m.name === n && !dead[+p])?.[0];
    // an open request's card sits in the asking pane (`from`); a held message's card in the receiver (`to`)
    if (ev.kind === "confirm") return void ((p) => p !== undefined && notice(+p, "approve"))(named(ev.reason === "needs_open" ? ev.msg?.from : ev.msg?.to));
    if (ev.kind === "rejected" && ev.reason !== "rejected_by_user") ((p) => p !== undefined && notice(+p, "failed"))(named(ev.msg?.from));
  }
  const withdrawTitles = (titles: string[]) => titles.length && invoke("withdraw", { titles }).catch(() => {});
  /// a kind that waits on you is withdrawn once the pane isn't waiting anymore (answered, closed, card gone)
  function sweep() {
    for (const [p, s] of [...nst.by]) if (p && !stillWaits(p, s.kind)) withdrawTitles(settle(nst, p));
  }
  // FR-76: bell history; unlike the macOS banner it may carry the task label (FR-69), being in-app only (SEC-33).
  // Newest first, max 100.
  // ponytail: kept in UI memory, so it clears when the app restarts; move to the daemon if it must outlive the UI
  type Note = { id: number; pane: number; agent: string; name: string; task: string; tab: string; ws: string; kind: NoticeKind; detail: string; at: number; seen?: boolean };
  let notes = $state<Note[]>([]);
  let bell = $state(false);
  let unfold = $state<Record<number, boolean>>({});
  let noteId = 0;
  /// FR-87: the pane on screen in the front window is seen as it happens, so its note never adds to the bell count
  const onScreen = (pane: number) => seen && !settingsOpen && !!tab && panes(tab.tree).includes(pane);
  function note(pane: number, kind: NoticeKind, detail = "") {
    const t = tabOf(pane);
    const w = wss.find((w) => t && w.tabs.includes(t));
    const n = { id: ++noteId, pane, agent: agentOf(pane), name: meta[pane].name || meta[pane].profile, task: labels[pane] ?? "", tab: t ? title(t) : "", ws: w?.name ?? "", kind, detail, at: Date.now(), seen: onScreen(pane) || undefined };
    notes = [n, ...notes].slice(0, 100);
  }
  /// bell line: the kind's word, then the FR-84 reason when it says more ("butuh izin · minta percaya folder")
  const kindText = (kind: NoticeKind, detail = "") => {
    const word = tt(wordKey(kind));
    // the FR-84 reasons that only restate the kind ("minta izin", "nunggu jawaban") add nothing
    const more = detail && detail !== "reason.permission" && detail !== "reason.input" ? tOr(detail, detail) : "";
    return more && more !== word ? `${word} · ${more}` : word;
  };
  const noteText = (n: Note) => kindText(n.kind, n.detail);
  /// kind of a pane that is `blocked`: FR-84 reason when the agent gave one, else a password prompt in a plain shell
  const blockedKindOf = (p: number): NoticeKind => {
    const m = meta[p];
    if (m?.reason) return blockedKind(waitingReasonKey(m.reason));
    return m && !AGENTS.includes(m.agent) && m.agent !== "custom" && !AGENTS.includes(m.busy ?? "") ? "password" : "permission";
  };
  /// is that pane still waiting for what the note says (permission, answer, password, a card to approve)?
  function stillWaits(pane: number, kind: NoticeKind) {
    if (kind === "approve") return !!approvalOf(pane);
    return meta[pane]?.status === "blocked";
  }
  // one row per pane (newest note, older ones folded); a permission still waiting goes first, the rest stay newest first
  const groups = $derived.by(() => {
    const by = new Map<number, Note[]>();
    for (const n of notes) by.get(n.pane)?.push(n) ?? by.set(n.pane, [n]);
    return [...by.values()].sort((a, b) => +waiting.has(b[0].id) - +waiting.has(a[0].id));
  });
  const unseen = $derived(groups.filter((g) => g.some((n) => !n.seen)).length);
  const noteWhere = (n: Note) => [n.ws, n.tab].filter(Boolean).join(" › ");
  // a waiting kind (permission, answer, password, approve) is still waiting only while it is its pane's newest note and the pane still waits
  const waiting = $derived.by(() => {
    const open = new Set<number>(), saw = new Set<number>();
    for (const n of notes) {
      if (saw.has(n.pane)) continue;
      saw.add(n.pane);
      if (KINDS[n.kind].waits && stillWaits(n.pane, n.kind)) open.add(n.id);
    }
    return open;
  });
  const noteTime = (at: number) => (now - at < 3600_000 ? ago(now - at) : new Date(at).toLocaleTimeString(loc(), { hour: "2-digit", minute: "2-digit" }));
  $effect(() => {
    if (!updOpen) return;
    const off = (e: PointerEvent) => !(e.target as Element).closest?.(".updcard, .updbtn") && (updOpen = false);
    window.addEventListener("pointerdown", off);
    return () => window.removeEventListener("pointerdown", off);
  });
  $effect(() => {
    if (!bell) return;
    const off = (e: PointerEvent) => !(e.target as Element).closest?.(".notes, .bellbtn") && (bell = false);
    window.addEventListener("pointerdown", off);
    return () => window.removeEventListener("pointerdown", off);
  });
  const attention = $derived(
    Object.keys(meta).map(Number).filter((p) => (stat(p) === "blocked" && enabled(blockedKindOf(p), notify)) || (stat(p) === "done" && !meta[p]?.waitingShell && enabled("done", notify))).length +
      (enabled("approve", notify) ? (msgData?.pending?.length ?? 0) + (msgData?.opens?.length ?? 0) : 0), // FR-87: cards waiting for your OK count too
  );
  $effect(() => {
    invoke("badge", { count: seen ? 0 : attention }).catch(() => {});
  });
  function onStatus(pane: number, status: string, shell = false, reason = "", at?: number, last?: string | null) {
    if (!meta[pane]) return;
    // FR-87: the first read after the UI connects says what the pane already was, not something that just happened; a
    // pane that finished while the app was closed must not open a bell entry or a banner. The daemon's status time says
    // whether it began before we started reading — a status from our own second may still be newer. Whole seconds, so a
    // status one second or more old is stale; without a time (older daemon) the first read stays quiet.
    const firstRead = !readStatus.has(pane);
    readStatus.add(pane);
    const stale = firstRead && (!at || at * 1000 + 1000 <= observingSince);
    if (at) statusAt[pane] = at * 1000;
    if (last !== undefined) previews[pane] = last ?? "";
    if (at && status === "blocked") blockedAt[pane] = at * 1000;
    if (at && (status === "done" || status === "idle")) quietAt[pane] = at * 1000;
    const previous = meta[pane];
    const changed = previous.status !== status || previous.waitingShell !== shell || (previous.reason ?? "") !== reason;
    meta[pane].status = status;
    meta[pane].waitingShell = shell;
    meta[pane].reason = reason;
    if (!changed) return;
    if (!at) statusAt[pane] = Date.now();
    if (status === "blocked") blockedAt[pane] = statusAt[pane];
    if (status === "done" || status === "idle") quietAt[pane] = statusAt[pane];
    else delete quietAt[pane];
    delete ack[pane];
    if (status === "done" || status === "idle") {
      refreshGit(pane); // toolbar refreshed per turn (TECH 7a)
      const w = wss.find((w) => w.id === wsIdOf(pane));
      if (w && wsPane(w) !== pane) refreshWsGit(w); // FR-116: the sidebar head
      if (changes?.pane === pane) loadChanges(pane); // FR-22: the panel is refreshed too
    }
    if (!stale && status === "blocked") {
      const key = waitingReasonKey(reason);
      notice(pane, blockedKind(key), { detail: reason ? (key ?? reason) : "" });
    }
    if (!stale && status === "done" && !shell) notice(pane, "done");
    sweep(); // FR-87: a banner whose pane isn't waiting anymore leaves Notification Center
  }

  // save the layout half a second after the last change (SEC-13: no screen content)
  // jalur1 item 5: only a change in the layout itself (tabs, panes, names, folders, sizes) schedules a save; what moves with the
  // agent's work (status, busy, git, limit...) rides along in the next save but doesn't trigger one
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let savedKey = "";
  $effect(() => {
    const panes = Object.entries(meta).map(([id, { waitingShell, reason, ...pane }]) => [id, pane] as const);
    const layout = { version: 1, boot, at, side: sideW, side_size: sideSize, side_show: sideShow, folded: !sidebar, panel: panelW, hosts, hosts_start: hostsStart, quit_hosts: quitHosts, workspaces: wss, panes: Object.fromEntries(panes) };
    if (!wss.length || !boot) return;
    const key = JSON.stringify({ ...layout, panes: panes.map(([id, { busy, shell, status, since, git, limit, limitAt, loginStep, subagents, ended, model, effort, ctx, ...p }]) => [id, p]) });
    if (key === savedKey) return;
    savedKey = key;
    const body = JSON.stringify(layout);
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => call("layout.save", { layout: JSON.parse(body) }).catch(() => {}), 500);
  });

  /// FR-116 stage 2: null = unknown, and then the card leaves it out
  function onPaneMeta(p: number, i: { model?: string | null; effort?: string | null; ctx?: number | null }) {
    const m = meta[p];
    if (!m) return;
    if (m.model !== (i.model || undefined)) m.model = i.model || undefined;
    if (m.effort !== (i.effort || undefined)) m.effort = i.effort || undefined;
    if (m.ctx !== (i.ctx ?? undefined)) m.ctx = i.ctx ?? undefined;
  }

  // FR-119 item 3 (TECH 70.2): what each machine is busy with ("" = this Mac), read every 5 s while the sidebar shows it.
  // Sederhana shows none, so nothing is read there. A daemon without `host.stats` simply has no numbers.
  let loads = $state<Record<string, Load>>({});
  let trails = $state<Record<string, { cpu: number; ram: number }[]>>({}); // 2 minutes = 24 answers
  let loadOpen = $state<string | null>(null);
  let appUse = $state<Use>({ cpu: null, rss: 0 }); // Gembala's own window: only read while the card of this Mac is open
  let rawStats: Record<string, Stats> = {};
  const meters = $derived(sidebar && !simple);
  // FR-131 (TECH 84.2): files two working agents both changed, per machine; the daemon tells every change
  let sharedAll = $state.raw<Shared>({});
  const shared = $derived(byPane(sharedAll));
  const loadShared = (host = "") =>
    call("files.shared", {}, host || undefined)
      .then((r) => (sharedAll = { ...sharedAll, [host]: Object.fromEntries((r?.roots ?? []).map((x: any) => [x.root, x.files])) }))
      .catch(() => {}); // an older daemon doesn't know it
  const shareName = (p: number) => labels[p] || paneLabel(p);
  function openShared(pane: number) {
    if (mdPanel && !canSwitch(mdDirty)) return; // unsaved Markdown stays in front, as in toggleFolder
    panelW = Math.min(innerWidth * 0.7, Math.max(panelW, 460));
    changes = null; drawer = false; mdPanel = null; mdRaw = false; mdEditing = false; folderPanel = null;
    sharePane = pane;
  }
  const muteShared = (pane: number, path: string) => call("files.mute", { pane, path }).catch((e) => say(errText(e)));
  /// both get the same text through their queue; an agent at work reads it when its turn ends
  async function tellShared(to: number[], body: string): Promise<string> {
    const errs = await Promise.all(to.map((p) => call("msg.send", { to: p, body, queue: true }).then(() => "", (e) => errText(e))));
    refreshMsgs();
    const bad = to.filter((_, i) => errs[i]);
    if (bad.length) return tt("share.sendFail", { names: bad.map(shareName).join(", "), why: errs.find(Boolean) ?? "" });
    say(tt("share.sent"));
    return "";
  }

  // FR-132 (TECH 84.3): finished work nobody checked, per machine
  let reviewAll = $state.raw<Record<string, ReviewItem[]>>({});
  const reviews = $derived(Object.values(reviewAll).flat());
  let reviewOpen = $state(false);
  let reviewNotes = $state<Record<string, ReviewNote[]>>({}); // typed, not sent yet
  const loadReview = (host = "") =>
    call("review.list", {}, host || undefined)
      .then((r) => (reviewAll = { ...reviewAll, [host]: (r?.items ?? []).map((i: any) => ({ ...i, host })) }))
      .catch(() => {}); // an older daemon doesn't know it
  const reviewSide = $derived.by(() => {
    const { open, today } = splitReview(reviews, now);
    return open.length || today.length ? { open: open.length, shown: reviewOpen } : null;
  });
  /// the daemon only knows a workspace by its id; one that is gone has no name
  const reviewWs = (i: ReviewItem) => (i.pane !== null && wss.find((w) => w.tabs.some((x) => panes(x.tree).includes(i.pane!)))?.name) || (wss.find((w) => w.id === i.workspace)?.name ?? "");
  $effect(() => void (at.ws, at.tab, untrack(() => (reviewOpen = false)))); // a tab was picked: show it

  // FR-134: open ports per machine, read in the same round, also without a sidebar (the pane head shows them)
  let portsOn = $state.raw<Record<string, Port[]>>({});
  const ports = $derived.by(() => {
    const by: Record<number, Port[]> = {};
    for (const r of Object.values(portsOn).flat()) (by[r.pane] ??= []).push(r);
    return by;
  });
  let portList = $state<{ pane: number; left: number; bottom: number } | null>(null);
  function openPorts(pane: number, e: Event) {
    const { left, bottom } = (e.currentTarget as HTMLElement).getBoundingClientRect();
    portList = portList?.pane === pane && portList.left === left ? null : { pane, left, bottom };
  }
  const portWhere = (p: number) => {
    const w = wss.find((x) => x.tabs.some((x) => panes(x.tree).includes(p)));
    const tb = w?.tabs.find((x) => panes(x.tree).includes(p));
    return [tb && (tb.focus === p ? title(tb) : paneLabel(p)), w?.name, hostOf(p) && hostLabel(hostOf(p)!)].filter(Boolean).join(", ");
  };
  async function stopPort(r: Port) {
    await call("port.stop", { pane: r.pane, pid: r.pid, port: r.port }).catch((e) => say(errText(e)));
    setTimeout(readLoads, 300);
  }
  async function readLoads() {
    if (document.hidden) return;
    const names = ["", ...hosts.filter((h) => hostState[h.name] === "ok").map((h) => h.name)];
    for (const k of Object.keys(loads)) if (!names.includes(k)) delete loads[k], delete rawStats[k], delete trails[k];
    const found: Record<string, Port[]> = Object.fromEntries(names.map((k) => [k, []]));
    await Promise.all(names.map(async (k) => {
      const s: Stats | null = await call("host.stats", { ports: true }, k || undefined).catch(() => null);
      found[k] = Array.isArray(s?.ports) ? s.ports : [];
      if (!meters || !s?.ram || !Array.isArray(s.panes)) return;
      const l = loadOf(rawStats[k] ?? null, s);
      rawStats[k] = s;
      loads[k] = l;
      if (l.cpu !== null) trails[k] = [...(trails[k] ?? []), { cpu: l.cpu, ram: (l.used / l.total) * 100 }].slice(-24);
    }));
    if (JSON.stringify(found) !== JSON.stringify(portsOn)) portsOn = found;
    if (loadOpen === "") {
      const rows = (await invoke<{ role: string; rss_kb: number; cpu: number }[]>("proc_list").catch(() => [])).filter((r) => r.role !== "daemon" && r.role !== "pane");
      appUse = { rss: rows.reduce((a, r) => a + r.rss_kb * 1024, 0), cpu: rows.reduce((a, r) => a + r.cpu, 0) / (rawStats[""]?.cores ?? 1) };
    }
  }
  $effect(() => {
    if (!meters) ((loadOpen = null), (loads = {}), (trails = {}), (rawStats = {}));
    if (!boot) return;
    untrack(() => void readLoads());
    // the first answer has no CPU share yet
    const soon = setTimeout(readLoads, 1000);
    const timer = setInterval(readLoads, 5000);
    return () => (clearTimeout(soon), clearInterval(timer));
  });
  function openLoad(name: string | null) {
    loadOpen = name;
    if (name === "") void readLoads();
  }

  // folder and process of each pane for the tab title, subtitle, and agent icon (FR-52)
  let batchOk = true; // false once the daemon says it has no `pane.infos`
  let hiddenPoll = 0;
  async function poll() {
    now = Date.now();
    // FR-114: a lost host tries again on its own schedule; an outdated one waits for an update
    for (const h of hosts) if (hostState[h.name] === "lost" && now >= (hostTry[h.name]?.at ?? 0)) void connectHost(h, false);
    void waitingUpdates();
    const ids = Object.keys(meta).map(Number).filter((p) => !dead[p] && !paneCut(p));
    // jalur1 item 2: a hidden window polls every 10 s, not never: FR-40 "long command done" and "asks for a password" are only
    // seen here. One batched `pane.infos` for this Mac's panes; host panes (their id picks the host) and an older daemon keep
    // `pane.info` per pane
    if (document.hidden) {
      if (now - hiddenPoll < 10_000) return;
      hiddenPoll = now;
    }
    const one = (p: number) => call("pane.info", { pane: p }).catch(() => null);
    const local = ids.filter((p) => !hostOf(p));
    let batch: Record<string, any> | null = null;
    if (local.length && batchOk) batch = await call("pane.infos", { panes: local }).catch((e) => ((batchOk = !/unknown_method|method_not_allowed/.test(errText(e))), null));
    const infos = await Promise.all(ids.map((p) => (batch && !hostOf(p) ? (batch[p] ?? null) : one(p))));
    for (const [k, p] of ids.entries()) {
      const i = infos[k];
      if (!i || !meta[p]) continue;
      if (i.cwd && meta[p].cwd !== i.cwd) {
        meta[p].cwd = i.cwd;
        refreshGit(p);
      }
      const busy = i.busy ? (i.name ?? (i.kind === "commandcode" ? "commandcode" : "proses")) : null;
      const m = meta[p];
      // agent typed in a shell pane (`m.busy` = agent in the previous poll): an empty status from the daemon when the agent
      // exits is used too, so "done" doesn't get stuck after its agent died
      if (AGENTS.includes(m.agent) || m.agent === "custom" || i.status || AGENTS.includes(m.busy ?? "")) {
        // status from the daemon: official hooks, or screen patterns for custom profiles and agents typed by hand (FR-4)
        onStatus(p, i.status, i.waiting_shell, i.reason, i.status_at, i.last);
      } else {
        // FR-40 for shell panes: a command longer than 30 seconds that finishes = done; waiting for a password = blocked
        if (busy && !m.busy) m.since = Date.now();
        if (i.password && m.status !== "blocked") {
          m.status = "blocked";
          notice(p, "password");
        } else if (!i.password && m.status === "blocked") (m.status = ""), sweep();
        if (!busy && m.busy && Date.now() - (m.since ?? Date.now()) >= notify.long_command_secs * 1000) {
          delete ack[p];
          m.status = "done";
          notice(p, "done");
        }
      }
      if (busy && busy !== m.busy && m.ended) delete m.ended; // FR-56: the finished block goes away once a new process runs
      // FR-99 P1: so does the "send it to an agent?" card: Send would swap the pane and close what runs there now
      if (busy && !m.busy && offer[p]) delete offer[p];
      if (m.busy !== busy) m.busy = busy;
      syncHold(p, i.limit ?? null, i.login ?? null);
      if (m.shell !== i.shell) m.shell = i.shell;
      // FR-69: label only while an agent runs in this pane
      const label = AGENTS.includes(m.agent) || AGENTS.includes(busy ?? "") ? cleanTitle(i.title, base(i.cwd)) : "";
      if (label) labels[p] !== label && (labels[p] = label);
      else if (labels[p]) delete labels[p];
      if (i.pane_name && meta[p].name !== i.pane_name) meta[p].name = i.pane_name;
      if (meta[p].policy !== i.policy) meta[p].policy = i.policy;
      if (meta[p].readable !== i.readable) meta[p].readable = i.readable;
      if (i.session && meta[p].session !== i.session) meta[p].session = i.session; // FR-68
      if ((i.account ?? "") !== (meta[p].accountName ?? "")) meta[p].accountName = i.account || undefined; // FR-61
      if ((i.subagents ?? 0) !== (meta[p].subagents ?? 0)) meta[p].subagents = i.subagents || undefined; // FR-101 item 1
      onPaneMeta(p, i);
      if ((i.account_id ?? "") !== (meta[p].accountId ?? "")) meta[p].accountId = i.account_id || undefined; // FR-68
      if ((i.owner_id ?? "") !== (meta[p].owner?.id ?? "")) meta[p].owner = i.owner_id ? { name: i.owner, id: i.owner_id } : undefined;
    }
  }

  // Esc the page doesn't use is passed by WebKit to the window = macOS leaves full screen; full screen is just fn+F
  const keepFullscreen = (e: KeyboardEvent) => e.key === "Escape" && e.preventDefault();
  let fullscreen = $state(false); // full screen: macOS window buttons disappear, their space in the sidebar goes too

  onMount(() => {
    call("account.list", {}).then((r) => { openEfforts = r.efforts ?? []; }).catch(() => {});
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("keydown", keepFullscreen);
    const win = getCurrentWindow();
    const onFull = () => win.isFullscreen().then((f) => (fullscreen = f)).catch(() => {});
    onFull();
    const unlistenFull = win.onResized(onFull);
    const unlisten = listen<string>("shortcut", ({ payload }) => run(payload));
    // FR-40: banner clicked = go to its pane; that pane's bell entries get marked seen too
    const unlistenClick = listen<number>("notify-click", ({ payload: p }) => {
      notes.forEach((n) => n.pane === p && (n.seen = true));
      if (meta[p] && !dead[p]) jumpTo(p);
    });
    const unlistenFinder = listen("finder-open", () => openFinder());
    const unlistenCfg = listen<any>("daemon", ({ payload }) => {
      // a host has its own settings, usage and version: they must not replace this Mac's on screen
      if (payload.host && payload.host !== "local" && ["config.changed", "usage.changed", "models.changed", "update.changed"].includes(payload.event)) return;
      if (payload.event === "config.changed") {
        cfg = payload.params;
        loadCombos();
      }
      if (payload.event === "pane.status") onStatus(payload.params.pane, payload.params.status, payload.params.shell, payload.params.reason, payload.params.status_at, payload.params.last);
      // a tab whose xterm is detached has no Tile listening for pane.exit
      if (payload.event === "pane.meta") onPaneMeta(payload.params.pane, payload.params);
      if (payload.event === "pane.exit" && !tiles[payload.params.pane]) onexit(payload.params.pane);
      // the daemon drops a gone pane's open/close cards before this event: reload them, or the card stays on screen
      if (payload.event === "pane.exit") refreshMsgs();
      if (payload.event === "pane.replace" && meta[payload.params.pane]) {
        // agent exits = empty status (the daemon clears it without a pane.status event; without this it stays "working")
        previews[payload.params.pane] = "";
        Object.assign(meta[payload.params.pane], { output: true, status: "", ended: { resume: payload.params.resume ?? null } });
        // FR-87: the agent itself failed; 126/127 = didn't start or wasn't found (the pane already says so), >128 = a
        // signal (Ctrl+C, closing it): not news
        const code = payload.params.code;
        if (typeof code === "number" && code >= 1 && code <= 125) notice(payload.params.pane, "failed");
        // an agent opened over a shell is done: the shell comes back with its log, and the finished session card moves to it
        const over = payload.params.pane as number;
        const under = meta[over]?.under;
        if (under !== undefined && meta[under] && !dead[under] && !meta[over].kind) {
          const resume = payload.params.resume ?? null;
          call("pane.close", { pane: over }).catch(() => {}).then(() => {
            onexit(over);
            if (meta[under]) meta[under].ended = { resume };
          });
        }
      }
      // FR-114: a host's ssh dropping is that host's business; only this Mac's daemon going is the old "lost"
      if (payload.event === "daemon.lost") payload.host && payload.host !== "local" ? hostLost(payload.host) : onLost();
      // FR-125: the host put a quiet agent to sleep itself; its tab stays, with the wake card
      if (payload.event === "host.slept") {
        const [rec] = cleanSleepers([payload.params.sleeper]);
        if (rec && meta[payload.params.pane]) slept(payload.params.pane, rec);
      }
      if (payload.event === "mobile.dropped") say([payload.host && payload.host !== "local" ? labelOf(payload.host) : "", tt("set.mob.droppedNow", { names: payload.params.names.join(", ") })].filter(Boolean).join(" · "));
      if (payload.event === "host.low" && payload.host) say(tt("host.ramLow", { host: labelOf(payload.host) }));
      if (payload.event === "console.changed" && payload.host) setConsoles(payload.host, payload.params);
      if (payload.event === "msg.event") (onMsgEvent(payload.params), refreshMsgs().then(sweep));
      if (payload.event === "harness.state") onRun(payload.params);
      if (payload.event === "harness.notice") runNotice(payload.params);
      if (payload.event === "mobile.opened") phoneTab(payload.params);
      if (payload.event === "telegram.changed") {
        const s = payload.params ?? { state: "off" };
        if (payload.host && payload.host !== "local") tgHosts[payload.host] = s;
        else tg = s;
      }
      // FR-93: the daemon verified a limit signal from the agent's own hook; the pane's buttons wait for a mockup
      if (payload.event === "pane.limit") {
        syncHold(payload.params.pane, payload.params.limit ?? null, meta[payload.params.pane]?.loginStep ?? null);
        if (payload.params.limit) notice(payload.params.pane, "limit");
      }
      // FR-32: Claude's hook says the login is no longer good; the next step is in pane.info.login (a card waits for a mockup)
      if (payload.event === "pane.login") {
        syncHold(payload.params.pane, meta[payload.params.pane]?.limit ?? null, payload.params.login?.step ?? null);
        if (payload.params.login) notice(payload.params.pane, "failed");
      }
      if (payload.event === "review.changed") loadReview(payload.host && payload.host !== "local" ? payload.host : "");
      if (payload.event === "files.shared") {
        const host = payload.host && payload.host !== "local" ? payload.host : "";
        sharedAll = { ...sharedAll, [host]: { ...sharedAll[host], [payload.params.root]: payload.params.files } };
      }
      // the daemon skipped events while this window's queue was full: reload what the events carry
      if (payload.event === "resync") {
        loadShared(payload.host && payload.host !== "local" ? payload.host : "");
        loadReview(payload.host && payload.host !== "local" ? payload.host : "");
        refreshMsgs().then(sweep);
        call("telegram.status").then((r) => (tg = r ?? { state: "off" })).catch(() => {});
        call("usage.list").then((r) => (usageRows = Array.isArray(r?.rows) ? r.rows : [])).catch(() => {});
        call("update.status").then((r) => (upd = r)).catch(() => {});
      }
      if (payload.event === "usage.changed") usageRows = Array.isArray(payload.params?.rows) ? payload.params.rows : [];
      if (payload.event === "models.changed") void refreshOpenModels(JSON.stringify([payload.params.agent, payload.params.account]));
      if (payload.event === "update.changed") upd = payload.params;
    });
    // an older daemon has no telegram.* (unknown_method): stays off
    call("telegram.status").then((r) => (tg = r ?? { state: "off" })).catch(() => {});
    call("usage.list").then((r) => (usageRows = Array.isArray(r?.rows) ? r.rows : [])).catch(() => {});
    loadShared();
    loadReview();
    // an older daemon has no update.* either: no update badge
    call("update.status").then((r) => (upd = r)).catch(() => {});
    getVersion().then((v) => (appVer = v)).catch(() => {});
    const timer = setInterval(poll, 2000);
    const hereTimer = setInterval(tellHere, 60_000);
    const onVisible = () => document.hidden || poll();
    document.addEventListener("visibilitychange", onVisible);
    // FR-15: dragging a file onto the window = quoted path pasted into the focused pane (bracketed paste, no Enter)
    const unlistenDrop = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type !== "drop" || !tab || dead[tab.focus] || !payload.paths.length) return;
      const pane = tab.focus;
      if (rich?.pane === pane) return void invoke<string[]>("resolve_paths", { paths: payload.paths }).then(addRichFiles).catch(() => {});
      // FR-59: editor shown = the path goes into the editor, not straight to the shell
      if (editorShown(pane)) invoke<string[]>("resolve_paths", { paths: payload.paths }).then((p) => insertPaths(pane, p)).catch(() => {});
      else attach(pane, payload.paths);
    });
    const onFocus = () => ((seen = true), withdrawTitles(clear(nst))); // FR-87: looked at = the banners are done with
    const onBlur = () => (seen = false);
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);
    (async () => {
      try {
        cfg = await call("config.get");
        loadCombos();
        // FR-59: bahan autocomplete
        homePath = (await homeDir().catch(() => "")).replace(/\/$/, "");
        findInstalled();
        invoke<string[]>("shell_history").then((h) => (zhist = h)).catch(() => {});
        await restore();
        restored = true;
        // panes alive from the previous run: the daemon is told their workspace (access rules SEC-4/21)
        for (const p of Object.keys(meta).map(Number).filter((p) => !dead[p])) call("pane.workspace", { pane: p, workspace: wsIdOf(p) }).catch(() => {});
        refreshMsgs();
        for (const w of wss) call("harness.state", { workspace: w.id }).then((r) => r?.run && onRun(r)).catch(() => {});
        observingSince = Date.now(); // FR-87: everything the daemon reports from here on can be an event
        poll();
        openFinder(); // FR-112: a file that launched the app
        // FR-21: new app + old daemon = ask first; restarting the daemon stops every pane
        const [d, app] = await Promise.all([call("daemon.info"), getVersion()]);
        if (d.daemon !== app) upgrade = { daemon: d.daemon, app, panes: (await call("pane.list")).length };
      } catch (e) {
        error = tt("main.connectFailed", { why: errText(e) });
      }
    })();
    return () => {
      clearInterval(timer);
      clearInterval(hereTimer);
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("keydown", keepFullscreen);
      unlistenFull.then((f) => f());
      unlisten.then((f) => f());
      unlistenClick.then((f) => f());
      unlistenFinder.then((f) => f());
      unlistenCfg.then((f) => f());
      unlistenDrop.then((f) => f());
    };
  });
  $effect(() => {
    if (!restored || !appVer) return;
    // FR-103: a new install shows the welcome card (FR-43) instead; nothing was seen, so remember it now
    if (!seenVersion && freshInstall) return void saveSeenVersion(appVer);
    // the card that opened itself follows the language; one opened by hand (palette, Settings) stays as it is
    whatsNewAuto = untrack(() => whatsNewAuto || whatsNew === null);
    if (whatsNewAuto) whatsNew = upgradeNotes(changelog, seenVersion, appVer, i18n.lang);
  });
  /// what Sidebar.svelte calls (FR-119, TECH 70.3): the page keeps state and actions, the sidebar draws
  const sideFn = {
    openReview: () => (reviewOpen = !reviewOpen),
    acctOf, addHostWorkspace, addWorkspace, agentLabel, ago, asDot, boxDot, closeRecipe, closeTabs, connectHost, copy, dismissHelperTip,
    dotOf, dragSide, goNeed, hasGridOf, helperDot, helperRows, helperStatus, home, hostName, jumpTo, needCountIn, needIcon,
    needSub, needTitle, needWho, newTab, openLoad, openPalette, openPorts, openTab, paneAgent, paneCut, profileMenu, relLink, rowEnd, rowParams, saveEdit, sendNow,
    showRecipe, skipUpdate, splitOf, startDrag, startHelperDrag, stat, tabMenu, tabStatus, title, wsMenu, wsPane,
    hostLine, hostMenu, hostOld, hostShown, renameHost,
    /// FR-114/125: the machine's status in the sidebar head: log in, connect, or offer its update
    hostClick: (name: string) => {
      const st = hostShown(name);
      if (st === "login") return void hostTerminal(`ssh ${name} true`);
      if (st !== "ok" && st !== "connecting") return void setHostOff(name, false);
      if (hostOld(name) && (!hostUpd[name] || hostUpd[name].err)) hostUpdAsk = name;
    },
    newTask: () => (newTask = true),
    sideMenu,
    openFlow: (wi: number) => {
      const same = at.ws === wi;
      if (!same) at = { ws: wi, tab: 0 };
      drawer = false;
      flow = !(same && flow);
    },
  };
  const dark = $derived((ui.theme === "system" ? (systemLight ? "light" : "dark") : ui.theme) === "dark");
  /// FR-102/FR-119: the foot of the sidebar
  const sideFoot = $derived({
    rows: sideShow.quota ? usageRows : [], installed, accounts: cfg?.values.accounts ?? [], active: usageActive, simple, tg, unseen, bell, dark, compact: sidebar && sideSize === "compact",
    showHint: !confirm && !picker && !askMode && !linkAsk && !settingsOpen && meta[tab?.focus ?? 0]?.status !== "blocked", resetHints: hintReset,
    onbell: () => (bell = !bell),
    ontelegram: () => ((settingsSec = "telegram"), (settingsOpen = true)),
    ontheme: () => void call("config.set", { section: "ui", key: "theme", value: dark ? "light" : "dark" }).catch(() => {}),
    onsettings: () => (settingsOpen = true),
  });
  /// where the panes start: right of the sidebar, or of the narrow rail it folds into. Ringkas has one width (pen 197).
  const sideWidth = $derived(sideSize === "compact" ? 212 : sideW);
  const left = $derived(sidebar ? sideWidth : 48);
  /// FR-129 (8), pen 207: too narrow for panes side by side: the tree stays as it is, only the focused one shows
  let winW = $state(innerWidth);
  const narrow = $derived(!!tab && !zoomed && cramped(gridOwner ? new Set(gridBox.map((r) => r.x)).size : columns(tab.tree), winW, winW - left - rightPad));
  const single = $derived(zoomed || narrow);
  const lines = $derived(tab && !single && !gridOwner ? dividers(tab.tree) : []);
  const chips = $derived(narrow && !gridOwner && tab ? panes(tab.tree) : []);
  const strip = $derived(!!(owner || gridOwner || chips.length));
</script>

<svelte:window bind:innerWidth={winW} />
{#snippet paneChips()}
  {#each chips as p (p)}
    <button class="gchip nchip" class:on={tab?.focus === p} class:blocked={stat(p) === "blocked"} aria-pressed={tab?.focus === p} title={paneStatusText(p) || undefined} onclick={() => tab && (tab.focus = p)}>
      <i class={stat(p)}></i><span class="gname">{shareName(p)}</span></button>
  {/each}
  {#if chips.length}<span class="grow"></span><small class="nhint">{tt("main.narrow")}</small>{/if}
{/snippet}
{#snippet icon(name: string)}
  <!-- ikon garis 12px gaya Warp; currentColor ikut warna chip -->
  <svg class="ic" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round">
    {#if name === "plus"}<path d="M8 3v10M3 8h10" />
    {:else if name === "file"}<path d="M4 1.5h5l3 3v10H4zM9 1.5v3h3" />
    {:else if name === "rich"}<path d="M2 3.5h12v7H2zM5 13.5h6M5 6h4" />
    {:else if name === "folder"}<path d="M1.5 3.5h4l1.5 1.5h7.5v8h-13z" />
    {:else if name === "branch"}<path d="M5 2.5v11M5 9c0-3 6-2 6-5.5M11 2.5v1" /><circle cx="11" cy="4" r="1.3" /><circle cx="5" cy="13" r="1.3" />
    {:else if name === "history"}<path d="M2.5 8a5.5 5.5 0 1 0 1.6-3.9M2.5 2.5v2h2M8 5v3l2 1.5" />
    {:else if name === "fork"}<circle cx="4.5" cy="3.5" r="1.3" /><circle cx="11.5" cy="3.5" r="1.3" /><circle cx="8" cy="12.5" r="1.3" /><path d="M4.5 5c0 3 3.5 3 3.5 6M11.5 5c0 3-3.5 3-3.5 6" />
    {:else if name === "sliders"}<path d="M2 5h7M12 5h2M2 11h2M7 11h7" /><circle cx="10.5" cy="5" r="1.5" /><circle cx="5.5" cy="11" r="1.5" />
    {:else if name === "gear"}<circle cx="8" cy="8" r="2" /><path d="M12.7 6.2L14.5 6.7L14.5 9.3L12.7 9.8L12.6 10.1L13.5 11.6L11.6 13.5L10.1 12.6L9.8 12.7L9.3 14.5L6.7 14.5L6.2 12.7L5.9 12.6L4.4 13.5L2.5 11.6L3.4 10.1L3.3 9.8L1.5 9.3L1.5 6.7L3.3 6.2L3.4 5.9L2.5 4.4L4.4 2.5L5.9 3.4L6.2 3.3L6.7 1.5L9.3 1.5L9.8 3.3L10.1 3.4L11.6 2.5L13.5 4.4L12.6 5.9z" />
    {:else if name === "bell"}<path d="M4 11.5V7a4 4 0 0 1 8 0v4.5l1 1H3zM6.5 14h3" />
    {:else if name === "mail"}<rect x="1.5" y="3.5" width="13" height="9" rx="1.5" /><path d="M2 4.5l6 4.5l6-4.5" />
    {:else if name === "send"}<path d="M4 12L12 4M6 4h6v6" />
    {:else if name === "tasks"}<path d="M2.5 4h11M2.5 8h11M2.5 12h11" />
    {:else if name === "phone"}<rect x="4.5" y="1.5" width="7" height="13" rx="1.5" /><path d="M7 12h2" />
    {:else if name === "bot"}<rect x="2.5" y="5.5" width="11" height="8" rx="1.5" /><path d="M8 5.5v-3M6 9v1M10 9v1" />
    {:else if name === "laptop"}<rect x="3" y="3" width="10" height="7" rx="1" /><path d="M1.5 12.5h13" />
    {:else if name === "server"}<rect x="2.5" y="2.5" width="11" height="4.5" rx="1" /><rect x="2.5" y="9" width="11" height="4.5" rx="1" /><path d="M5 4.8h.01M5 11.3h.01" />
    {:else if name === "right"}<path d="M3 8h10M9 4l4 4-4 4" />{/if}
  </svg>
{/snippet}

{#snippet chip(c: string, pane: number, g: any)}
  {#if meta[pane]?.kind && (c === "attach" || c === "rich_input")}
    <!-- PLAN-CC-PANE: both type into a PTY; a structured pane has its own input -->
  {:else if c === "attach"}
    <button class="chip box c-attach" title={tt("chip.attachTip")} aria-label={tt("chip.attach")} onclick={async () => attach(pane, await invoke<string[]>("pick_files"), true)}>{@render icon("plus")}{#if simple}<span class="cl">{tt("chip.attach")}</span>{/if}</button>
  {:else if c === "diff" && g?.repo && g.files}
    <button class="chip box c-diff" title={tt("chip.diffTip", { key: combo("pane.diff.toggle") })} onclick={() => openChanges(pane)}>{@render icon("file")}{tt("chip.changes", { n: g.files })} <span class="plus">+{g.add}</span> <span class="minus">−{g.del}</span></button>
  {:else if c === "rich_input"}
    <button class="chip box c-rich" onclick={() => openRich(pane)}>{@render icon("rich")}<span class="cl">{tt("chip.rich")} <span class="n">{combo("pane.input.rich")}</span></span></button>
  {:else if c === "cwd"}
    <button class="chip box quiet c-cwd" class:on={folderPanel?.pane === pane} title="{meta[pane]?.cwd ?? ""} · {tt("folder.toggle")}" aria-pressed={folderPanel?.pane === pane} onclick={() => toggleFolder(pane)}>{@render icon("folder")}{short(meta[pane]?.cwd) || "~"}</button>
  {:else if c === "branch" && g?.repo && g.branch}
    <!-- the branch isn't cut; the folder gives way (TECH 19 #9) -->
    <span class="chip box c-branch">{@render icon("branch")}{g.branch}{g.ahead ? ` ↑${g.ahead}` : ""}{g.behind ? ` ↓${g.behind}` : ""}</span>
  {:else if c === "settings"}
    <button class="chip box c-set" title={tt("set.title")} aria-label={tt("chip.settingsAria")} onclick={() => (settingsOpen = true)}>{@render icon("sliders")}</button>
  {/if}
{/snippet}

{#if portList}
  <PortList rows={Object.values(portsOn).flat()} pane={portList.pane} at={portList} whereOf={portWhere} remote={(p) => !!hostOf(p)} oncopy={copy} onstop={stopPort}
    onbrowse={(url) => invoke("open_url", { url }).catch((e) => say(errText(e)))} onpane={(p) => ((portList = null), jumpTo(p))} onclose={() => (portList = null)} />
{/if}
{#if sidebar}
  <Sidebar bind:wss bind:editing bind:updOpen bind:hostEdit {at} {meta} {hosts} {hostGroups} {hostState} {hostTry} {hostUpd} {runs} {needList} {order} {rtabs} {showKey}
    {previews} showPreview={!!ui.sidebar_preview} {labels} {loads} {ports} {shared} review={reviewSide} {loadOpen} {dragging} {latestHelper} {helperTip} asking={!!(confirm || picker || askMode || linkAsk)}
    mdPane={mdPanel && mdDirty ? mdPanel.pane : null} {simple} full={fullscreen} {now} {upd} {updNew} {appVer} width={sideWidth} foot={sideFoot} fn={sideFn}
    compact={sideSize === "compact"} show={sideShow} bind:needOnly />
  {#if loadOpen !== null && loads[loadOpen]}
    {@const l = loads[loadOpen]}
    <LoadCard name={loadOpen ? labelOf(loadOpen) : tt("host.thisMac")} load={l} trail={trails[loadOpen] ?? []} own={loadOpen ? l.daemon : sum([l.daemon, appUse])}
      wss={wss.filter((w) => (w.host ?? "") === loadOpen)} left={left + 10} agentOf={paneAgent} idle={(p) => !stat(p) || stat(p) === "idle"} {title}
      codeOf={(p) => meta[p]?.name ?? ""} onopen={(o) => o || (loadOpen = null)} onpane={(p) => ((loadOpen = null), jumpTo(p))}
      onclosepane={(p) => (jumpTo(p), void askClose(p))} />
  {/if}
{:else}
  <SideRail {wss} {at} {meta} {hostGroups} {hostState} {runs} {needList} {rtabs} {showKey} full={fullscreen} {simple} {now} {updNew} foot={sideFoot} fn={sideFn}
    onunfold={(card) => ((sidebar = true), card && (updOpen = true))} />
{/if}
{#if bell}
  <!-- FR-76: bell stays available even when the sidebar is hidden. -->
  <div class="notes" class:narrow={!sidebar} role="dialog" aria-label={tt("bell.title")}>
      <div class="nhead"><b>{tt("bell.title")}</b>{#if unseen}<button class="nlink" onclick={() => notes.forEach((n) => (n.seen = true))}>{tt("bell.markAll")}</button>{/if}</div>
      <div class="nlist">
        {#each groups as g, i (g[0].pane)}
          {@const n = g[0]}
          {@const past = KINDS[n.kind].waits && !waiting.has(n.id)}
          {#if noteWhere(n) && (i === 0 || noteWhere(groups[i - 1][0]) !== noteWhere(n))}<div class="nwhere">{noteWhere(n)}</div>{/if}
          <button class="nrow" class:seen={g.every((o) => o.seen)} class:past onclick={() => (g.forEach((o) => (o.seen = true)), (bell = false), meta[n.pane] && !dead[n.pane] && jumpTo(n.pane))}>
            <span class="dot {n.kind}" aria-hidden="true"></span>
            <span class="nmain">
              <span class="ntitle">{#if GLYPH[n.agent]}<span class="aico {n.agent}">{GLYPH[n.agent]}</span>{/if}{simple ? paneLabel(n.pane) : n.name}{n.task && n.task !== n.tab ? ` · ${n.task}` : ""}</span>
              <span class="nwhat">{noteText(n)}{#if past}{` · ${meta[n.pane] && !dead[n.pane] ? tt("bell.answered") : tt("bell.closed")}`}{/if}</span>
            </span>
            <span class="k">{noteTime(n.at)}</span>
          </button>
          {#if g.length > 1}
            <button class="nmore" aria-expanded={!!unfold[n.pane]} onclick={() => (unfold[n.pane] = !unfold[n.pane])}>{unfold[n.pane] ? tt("bell.hide") : tt("bell.earlier", { n: g.length - 1 })}</button>
            {#if unfold[n.pane]}
              {#each g.slice(1) as o (o.id)}
                <div class="nold"><span>{noteText(o)}{KINDS[o.kind].waits ? ` · ${tt("bell.answered")}` : ""}{o.task && o.task !== n.task ? ` · ${o.task}` : ""}</span><span class="k">{noteTime(o.at)}</span></div>
              {/each}
            {/if}
          {/if}
        {:else}
          <div class="nempty">{tt("bell.empty")}</div>
        {/each}
      </div>
      <div class="nfoot">{tt("bell.foot")}</div>
  </div>
{/if}

{#if !sidebar}<div class="drag top" style:left="48px" data-tauri-drag-region></div>{/if}

{#if paneDrag?.src}
  {@const s = paneDrag.src}
  <div class="dragsrc" style:left="{s.left}px" style:top="{s.top}px" style:width="{s.width}px" style:height="{s.height}px"><span>{tt("drag.moving", { name: s.name })}</span></div>
  <div class="draghint" style:left="{s.hint.left}px" style:top="{s.hint.top}px" style:width="{s.hint.width}px"><span>{tt("drag.hint")}</span></div>
{/if}
{#if paneDrag?.zone}
  {@const z = paneDrag.zone}
  <div class="dropzone" class:bad={z.bad} style:left="{z.left}px" style:top="{z.top}px" style:width="{z.width}px" style:height="{z.height}px"><span>{z.label}</span></div>
{/if}
{#if gridOwner && ws}
  {@const go = gridOwner}
  <!-- FR-101 varian B: strip over the grid, one chip per pane (drag = reorder, ✕ = out of the grid) -->
  <div class="helper-head gstrip" style:left="{left}px" style:top={sidebar ? "0" : "28px"} style:right="{rightPad}px">
    {#each gridTabs as t, i (t.id)}
      {@const ag = paneAgent(t.focus)}
      <div class="gchip" class:on={tab?.id === t.id} class:blocked={helperBlocked(t)} class:dropl={chipDrag && chipDrag.over === i && chipDrag.from > i} class:dropr={chipDrag && chipDrag.over === i && chipDrag.from < i}
        data-chip={i} role="button" tabindex="0" title={helperBlocked(t) ? tt("grid.waiting") : undefined}
        onpointerdown={(e) => startChipDrag(e, go, i)} onclick={() => openTab(at.ws, t)} onkeydown={(e) => e.key === "Enter" && openTab(at.ws, t)}>
        {#if ag}<span class="aico {ag}">{GLYPH[ag] ?? "›"}</span>{/if}
        <span class="gname">{meta[t.focus]?.name || title(t)}</span>
        {#if t.id === go.id}<span class="gtag">{simple ? tt("grid.ownerSimple") : tt("grid.owner")}</span>
        {:else}<button class="gx" aria-label={tt("grid.remove", { name: meta[t.focus]?.name || title(t) })} title={tt("grid.remove", { name: meta[t.focus]?.name || title(t) })} onclick={(e) => (e.stopPropagation(), leaveGrid(go, t.id))}>×</button>{/if}
      </div>
    {/each}
    <button class="gadd" onclick={openJejerin}>{tt("grid.addHelper")}</button>
    <span class="grow"></span>
    {#if simple}<span class="gcount">{tt("grid.count", { n: gridTabs.length })} ·</span>{/if}
    {#if gridTabs.length < GRID_MAX}
      <button class="mini" title={go.gridRows ? tt("grid.cols") : tt("grid.rows")} aria-label={go.gridRows ? tt("grid.cols") : tt("grid.rows")} onclick={() => (go.gridRows = go.gridRows ? undefined : true)}>{go.gridRows ? "◫" : "⊟"}</button>
    {/if}
    <button class="mini" onclick={singleScreen}>{simple ? tt("grid.singleSimple") : tt("grid.single")}</button>
  </div>
{:else if owner && ws}
  <div class="helper-head" style:left="{left}px" style:top={sidebar ? "0" : "28px"} style:right="{rightPad}px">
    <button class="mini" onclick={() => openTab(at.ws, owner)}>← {title(owner)}</button>
    <span>› {simple ? tt("helper.simple", { name: title(owner) }) : tab ? title(tab) : ""}</span>
    <button class="mini" onclick={openJejerin}>▦ {tt("helper.jejerin")}</button>
    {@render paneChips()}
  </div>
{:else if chips.length}
  <div class="helper-head gstrip" style:left="{left}px" style:top={sidebar ? "0" : "28px"} style:right="{rightPad}px">{@render paneChips()}</div>
{/if}
{#if jejerin && ws}
  {@const jo = ws.tabs.find((t) => t.id === jejerin!.owner)}
  {#if jo}
    {@const kids = helpersOf(jo)}
    {@const n = jejerin.ids.length + 1}
    <div class="jback" onpointerdown={() => (jejerin = null)} role="presentation"></div>
    <div class="jejerin" style:left={`${jejerin.pos?.left ?? left + 12}px`} style:top={jejerin.pos ? `${jejerin.pos.top}px` : sidebar ? "36px" : "64px"} role="dialog" aria-label={tt("helper.jejerin")}>
      <b>{tt("helper.jejerinTitle")}</b>
      {#each kids as k (k.id)}
        {@const on = jejerin.ids.includes(k.id)}
        {@const ag = paneAgent(k.focus)}
        {@const full = !on && n >= GRID_MAX}
        <label class="jrow" class:off={full} title={full ? tt("grid.max") : undefined}>
          <input type="checkbox" checked={on} disabled={full} onchange={() => jejerin && (jejerin.ids = on ? jejerin.ids.filter((x) => x !== k.id) : [...jejerin.ids, k.id])} />
          {#if ag}<span class="aico {ag}">{GLYPH[ag] ?? "›"}</span>{/if}
          <span class="jname">{meta[k.focus]?.name || title(k)}</span>
          <span class="st {stat(k.focus)}">{helperStatus(k.focus)}</span>
        </label>
      {/each}
      <div class="jprev" aria-hidden="true">
        {#each gridRects(n, jo.gridRows, jo.gridRatio) as r, i (i)}
          <i style:left={pct(r.x)} style:top={pct(r.y)} style:width={pct(r.w)} style:height={pct(r.h)}>{i === 0 ? (simple ? tt("grid.ownerSimple") : tt("grid.owner")) : i}</i>
        {/each}
      </div>
      <div class="jacts">
        <button class="mini" onclick={() => (jejerin = null)}>{tt("common.cancel")} <span class="keys">Esc</span></button>
        <button class="mini pri" disabled={!jejerin.ids.length} onclick={applyJejerin}>{tt("helper.jejerinN", { n })}</button>
      </div>
    </div>
  {/if}
{/if}
<div class="grid" style:left="{left}px" style:top={sidebar ? (strip ? "32px" : "0") : (strip ? "60px" : "28px")} style:right="{rightPad}px" bind:this={box}>
  {#if ws && !tab}
    <div class="empty">
      <span>{tt("main.wsEmpty", { name: ws.name })}</span>
      <button class="mini" onclick={openPicker}>+ Tab <span class="keys">{combo("tab.new")}</span></button>
    </div>
  {/if}
  {#if error}<p class="error">{error}</p>{/if}
  {#each wss as w, wi (w.id)}
    {#each w.tabs as t, ti (t.id)}
      {@const gi = at.ws === wi && gridOwner ? gridOwner.grid!.indexOf(t.id) : -1}
      {@const compared = gi >= 0}
      {@const here = at.ws === wi && at.tab === ti}
      {@const active = here || compared}
      {#each [...rects(t.tree)] as [pane, r] (pane)}
        {@const hidden = !active || (compared && pane !== t.focus) || (single && (pane !== t.focus || !here))}
        {@const rr = single ? { x: 0, y: 0, w: 1, h: 1 } : compared ? gridBox[gi] : r}
        <!-- FR-55: toolbar for agent panes from a profile, and agents typed by hand while running -->
        {@const bar = !dead[pane] && ([...AGENTS, "custom"].includes(meta[pane]?.agent ?? "") || AGENTS.includes(meta[pane]?.busy ?? ""))}
        {@const split = panes(t.tree).length > 1}
        {@const head = !zoomed}
        <!-- FR-129 (5), pen 199: three or more panes side by side = a one-line head -->
        {@const slim = !single && (compared ? gridTabs.length : panes(t.tree).length) >= 3}
        {@const g = meta[pane]?.git}
        <div
          class="tile"
          class:slim
          class:cur={split && !zoomed && pane === t.focus}
          class:dim={active && pane !== t.focus && panes(t.tree).length > 1}
          class:gfocus={compared && here && pane === t.focus}
          class:gwait={compared && helperBlocked(t) && pane === t.focus}
          style:display={hidden ? "none" : "block"}
          style:left={pct(rr.x)}
          style:top={pct(rr.y)}
          style:width={pct(rr.w)}
          style:height={pct(rr.h)}
          onpointerdown={() => { t.focus = pane; if (compared) at = { ws: wi, tab: ti }; }}
          role="presentation"
        >
          {#if asleep[pane]}
            {@const h = hostOf(pane)}
            {@const why = waking[pane] ?? ""}
            <!-- FR-125: the host knows this pane but runs nothing for it; it starts only when asked -->
            <div class="dead">
              <span>{tt(asleep[pane].state === "keputus" ? "host.cutTurn" : "host.asleep", { host: h ? hostLabel(h) : "" })}</span>
              <span class="keys">{asleep[pane].name || asleep[pane].profile} · {asleep[pane].cwd || "~"}</span>
              {#if why}<span class="keys">{why.includes("no_session") ? tt("host.noSession") : why.split("\n")[0].slice(0, 160)}</span>{/if}
              {#if why.includes("no_session")}
                <button class="mini" onclick={() => wakePane(pane, true)}>{tt("host.wakeFresh")}</button>
              {:else}
                <button class="mini" disabled={pane in waking && !why || !h || hostState[h.name] !== "ok"} onclick={() => wakePane(pane)}>{tt("host.wake")}</button>
              {/if}
            </div>
          {:else if dead[pane]}
            <div class="dead">
              <span>{tt("pane.dead")}</span>
              <span class="keys">{meta[pane]?.name || meta[pane]?.profile} · {home(meta[pane]?.cwd) || "~"}</span>
              <button class="mini" onclick={() => restart(pane)}>{tt("pane.restart", { name: meta[pane]?.profile ?? "shell" })}</button>
            </div>
          {:else}
            {#if head}
              <!-- FR-37: thin head, also when the tab has only one pane (Gembala.pen 02) -->
              {@const hs = stat(pane)}
              {@const task = labels[pane] || meta[pane]?.busy || ""}
              <div class="head" class:on={split && pane === t.focus} onpointerdown={(e) => startPaneDrag(e, t, pane)} role="presentation">
                <!-- pen 199: agent mark, what it works on, and under it the pane and account (one line when slim) -->
                <AgentBox agent={paneAgent(pane)} dot={paneAgent(pane) || stText(hs) ? boxDot(pane, asDot(hs)) : ""} big={!slim} />
                <span class="hname"><b>{task || paneLabel(pane)}</b>{#if !slim}<small>{[task ? paneLabel(pane) : "", acctOf(pane)].filter(Boolean).join(", ")}</small>{/if}</span>
                {#if ports[pane]}<button class="portchip" title={tt("port.title")} aria-label="{tt("port.title")}: {portText(ports[pane])}" onclick={(e) => openPorts(pane, e)}><Icon name="globe" size={11} />{portText(ports[pane])}</button>{/if}
                {#if shared[pane]}<button class="portchip both" title={tt("share.chipTip")} onclick={() => openShared(pane)}><Icon name="files" size={11} />{tt("share.chip", { n: shared[pane].length })}</button>{/if}
                {#if stText(hs)}<span class="st {hs}">{paneStatusText(pane)}</span>{/if}
                <!-- FR-27: token saver on for this pane (read, test log, artifacts are reduced) -->
                {#if meta[pane]?.saver}<span class="hsaver" title={tt("pane.saverTip")}>{tt("pane.saver")}</span>{/if}
                <!-- FR-127: this pane is open in an ssh terminal too; ending that session leaves the code as it is -->
                {#if sshOn(pane)}
                  {@const s = sshOn(pane)!}
                  <span class="hssh" title={tt("host.sshTip", { from: s.from || "?" })}>{tt("host.sshOpen")}{s.size ? ` · ${s.size.cols} × ${s.size.rows}` : ""}</span>
                  <button class="hb hkick" onclick={() => kickSsh(pane, s.id)}>{tt("host.sshKick")}</button>
                {:else if kicked[pane]}
                  <span class="hssh" title={tt("host.sshKicked")}>{tt("host.sshKicked")}</span>
                  <button class="hb hkick" onclick={() => (delete kicked[pane], (settingsSec = "host"), (settingsOpen = true))}>{tt("host.sshNewCode")}</button>
                  <button class="hb" aria-label={tt("host.sshHide")} title={tt("host.sshHide")} onclick={() => delete kicked[pane]}>×</button>
                {/if}
                {#if heldBy(pane)}
                  {@const r = heldBy(pane)!}
                  {@const held = tt("pane.held", { recipe: r.recipe, step: r.steps[r.current!]?.name ?? "" })}
                  <span class="hssh" title={held}>{held}</span>
                  <button class="hb hkick" onclick={() => call("harness.takeover", { run: r.run }).then((x) => x?.run && onRun(x)).catch((e) => say(errText(e)))}>{tt("hn.takeover")}</button>
                {:else if drafting[pane] && rtabs.some((x) => x.key === drafting[pane])}
                  <span class="hssh" title={tt("pane.drafting")}>{tt("pane.drafting")}</span>
                  <button class="hb hkick" onclick={() => showRecipe(drafting[pane], wi)}>{tt("pane.backToForm")}</button>
                {/if}
                <!-- FR-78: add-ons of the running agent in this workspace, names in the tooltip -->
                {#if addonsOf(pane).length}<span class="hadd" title="Add-on: {addonsOf(pane).join(', ')}">{ttn("pane.addons", addonsOf(pane).length)}</span>{/if}
                <!-- the folder once is enough: the agent toolbar already shows it -->
                {#if !(bar && [...toolbar.left, ...toolbar.right].includes("cwd"))}<span class="hcwd" title={home(meta[pane]?.cwd)}>{short(meta[pane]?.cwd)}</span>{/if}
                {#if compared && t.id === gridOwner?.id}<span class="gtag">{simple ? tt("grid.ownerSimple") : tt("grid.owner")}</span>{/if}
                {#if compared && helperBlocked(t) && pane === t.focus}<span class="gwaitl">{tt("grid.waiting")}</span>{/if}
                <span class="grow"></span>
                {#if !compared && !t.parent && pane === t.focus && helpersOf(t).length}<button class="hb jbtn" title="{tt("helper.jejerin")} {combo("tab.helper.compare")}" onclick={openJejerin}>▦ <span class="ht">{tt("helper.jejerin")}</span></button>{/if}
                <!-- FR-99 P2: the second door to the message box; the count = cards waiting in this pane -->
                {#if cardsFor(pane).length}
                  <button class="hb msgbox" title={tt("msg.title")} onclick={() => openDrawer("msgs")}>
                    <span class="ht">{tt("msg.open")}</span> <span class="n">{cardsFor(pane).length}</span>
                  </button>
                {/if}
                {#if !compared}
                  <button class="hb" title="{tt("drag.right")} {combo("pane.split.right")}" aria-label={tt("drag.right")} onclick={() => splitFocused("row")}>◫</button>
                  <button class="hb" title="{tt("drag.down")} {combo("pane.split.down")}" aria-label={tt("drag.down")} onclick={() => splitFocused("col")}>⊟</button>
                {/if}
                <button class="hb" title="{tt("menu.closePane")} {combo("pane.proc.close")}" aria-label={tt("menu.closePane")} onclick={() => askClose(pane)}>×</button>
              </div>
            {/if}
            {@const ed = editorShown(pane) && (!compared || (here && pane === t.focus))}
            <div class="body" class:withbar={bar} class:withhead={head} class:withedit={ed} class:withpbar={barShown(pane) || !!setups[pane]} oncontextmenu={(e) => paneMenu(e, pane)} role="presentation">
              <!-- FR-99 P2: the agent's own question, read from its screen; the buttons are the bot's buttons. The original
                   dialog stays visible in the terminal below. A pane whose bar is off keeps its own dialog as before. -->
              {#if barShown(pane)}
                {@const d = dialogs[pane] ?? {}}
                {@const nk = paneNeedKind(pane)}
                <div class="pbar {nk}" role="status">
                  <div class="pq">
                    {#if nk === "password"}
                      <b>{tt("bar.password", { name: barWho(pane) })}</b>
                      <small>{tt("bar.passwordNote")}</small>
                    {:else if nk === "trust"}
                      <b>{tt("bar.trust", { name: barWho(pane) })}</b>
                      <small>{tt("bar.trustNote")}</small>
                    {:else if nk === "answer"}
                      <b>{tt("bar.answer", { name: barWho(pane) })}</b>{#if d.question}<span class="qtext">{d.question}</span>{/if}
                    {:else}
                      <b>{tt("bar.permission", { name: barWho(pane) })}</b>{#if d.ask}<span class="cmd">{d.ask}</span>{/if}
                      {#if d.why}<small class="why">{d.why}</small>{/if}
                    {/if}
                  </div>
                  {#if nk === "answer"}
                    {#if d.options?.length}
                      <div class="optlist">
                        {#each d.options as o (o.key)}
                          <button class="opt" onclick={() => answerPane(pane, o.key)}><span class="num">{o.key}</span>{barLabel(o)}</button>
                        {/each}
                      </div>
                    {/if}
                    <div class="reply">
                      <input class="rin" bind:value={answerText[pane]} placeholder={tt("bar.replyPh")} aria-label={tt("bar.replyPh")}
                        onkeydown={(e) => {
                          if (e.key === "Enter" && answerText[pane]?.trim()) (e.preventDefault(), answerPane(pane, undefined, answerText[pane]));
                        }} />
                      <button class="mini pri" disabled={!answerText[pane]?.trim()} onclick={() => answerPane(pane, undefined, answerText[pane])}>{tt("common.send")}</button>
                    </div>
                  {:else if d.options?.length}
                    <div class="acts">
                      {#each d.options as o (o.key)}
                        <button class="mini {o.key === "esc" ? "danger" : o.key === "1" || o.key === "once" ? "pri" : ""}" onclick={() => answerPane(pane, o.key)}>
                          {barLabel(o)}{#if !simple}<span class="keys">{keyHint(o.key)}</span>{/if}
                        </button>
                      {/each}
                      <small>{tt("bar.alsoType")}</small>
                    </div>
                  {:else}
                    <div class="acts">
                      {#if nk !== "password"}<button class="mini pri" onclick={() => tiles[pane]?.focus()}>{tt("bar.openAnswer")}</button>{/if}
                      {#if nk === "permission"}<small>{tt("bar.unknown")}</small>{/if}
                    </div>
                  {/if}
                  {#if barError[pane]}<div class="berr" role="alert">{barError[pane]}</div>{/if}
                </div>
              {/if}
              {#if setups[pane]}
                <WtSetup run={{ ...setups[pane], dir: home(setups[pane].dir) }} agent={setups[pane].agent} onretry={() => runSetup(pane)} onskip={() => skipSetup(pane)} oncancel={() => cancelSetup(pane)}
                  onremove={() => removeSetup(pane)} onkeep={() => endSetup(pane, false)} />
              {/if}
              <div class="tslot" class:withpbar={barShown(pane) || !!setups[pane]}>
              {#if active && meta[pane]?.kind === "commandcode"}
              <StructuredPane {pane} agent={meta[pane].agent === "agy" ? "agy" : meta[pane].agent === "omp" ? "omp" : "commandcode"} cwd={meta[pane].cwd ?? ""} efforts={openEfforts}
                focused={at.ws === wi && at.tab === ti && pane === t.focus && lempar?.pane !== pane && rich?.pane !== pane}
                bind:model={() => meta[pane]?.ccModel ?? "", (x) => meta[pane] && (meta[pane].ccModel = x)}
                bind:effort={() => meta[pane]?.ccEffort ?? "", (x) => meta[pane] && (meta[pane].ccEffort = x)}
                onterminal={(session) => newTab(meta[pane]?.profile, wi, undefined, { cwd: meta[pane]?.cwd ?? undefined, session, resume: !!session })}
                onshell={async () => {
                  if (meta[pane]?.under === undefined) return void swapToProfile(pane, "shell");
                  await call("pane.close", { pane }).catch(() => {});
                  onexit(pane);
                }}
                resume={meta[pane].ccResume ?? ""} onresumed={() => meta[pane] && delete meta[pane].ccResume} />
              {:else if active || setups[pane]}
              <!-- FR-133: a worktree being made ready keeps its terminal while another tab is open: it reads the command's end -->
              <Tile bind:this={tiles[pane]} {pane} codexPane={agentOf(pane) === "codex"} ssh={sshOn(pane)?.size ?? null} focused={at.ws === wi && at.tab === ti && pane === t.focus && lempar?.pane !== pane && rich?.pane !== pane && !ed} {ui} zoom={zoom + (meta[pane]?.zoom ?? 0)} {onexit} onlink={(url: string) => onlink(pane, url)}
                onpasted={(path: string) => meta[pane] && (meta[pane].pastes = [...(meta[pane].pastes ?? []), path])}
                online={(line: string) => onLine(pane, line)} onkey={(key: string) => onMentionKey(pane, key)}
                onprompt={(on: boolean) => ((atPrompt[pane] = on), on || (ran[pane] = true))}
                onused={() => (ran[pane] = true)}
                ondone={(cmd: string, code: number) => (setups[pane] ? setupDone(pane, code) : setOffer(pane, cmd, code))}
                busy={atPrompt[pane] === false} fixer={fixerOf(pane) === undefined ? "" : agentLabel(fixerOf(pane)!)}
                onblock={(kind: string, text: string) => {
                  if (kind === "output") return void (outputOf = pane);
                  if (kind === "fix") return void askFix(pane, text);
                  // last session of an agent pane from a profile: rerun its pane (official hooks), not typed into the shell
                  if (kind === "run" && meta[pane]?.ended?.resume === text && AGENTS.includes(meta[pane].agent)) return void resumeEnded(pane);
                  // FR-56 timeline: Resume/Rerun = run the command in this pane (through the editor so it lands in history)
                  if (kind === "run" && editorShown(pane)) return void ((draft[pane] = text), runDraft(pane));
                  if (kind !== "reuse") return void copy(text);
                  if (!editorShown(pane)) return void copy(text); // editor not shown (e.g. a TUI running): just copy
                  draft[pane] = text;
                  document.querySelector<HTMLTextAreaElement>(`[data-editor="${pane}"]`)?.focus();
                }}
                onfocusin={() => editorShown(pane) && setTimeout(() => document.querySelector<HTMLTextAreaElement>(`[data-editor="${pane}"]`)?.focus(), 0)}
                ontype={(text: string) => {
                  if (!editorShown(pane)) return false;
                  draft[pane] = (draft[pane] ?? "") + text;
                  onEditorInput(pane);
                  document.querySelector<HTMLTextAreaElement>(`[data-editor="${pane}"]`)?.focus();
                  return true;
                }} />
              {/if}
              {#if paneCut(pane)}
                {@const h = hostOf(pane)!}
                <!-- FR-114 mockup 45: the host keeps the pane running; this is the last screen seen -->
                <div class="hostcut" role="alert">
                  <b>{tt(hostState[h.name] === "outdated" ? "host.cutOldTitle" : hostState[h.name] === "newer" ? "hostnew.title" : hostState[h.name] === "off" ? "host.offTitle" : "host.cutTitle", { host: hostLabel(h) })}</b>
                  <p>{tt(hostState[h.name] === "outdated" ? "host.cutOldBody" : hostState[h.name] === "newer" ? "hostnew.sub" : hostState[h.name] === "off" ? "host.offBody" : "host.cutBody", { host: hostLabel(h), pane: meta[pane]?.name ?? "" })}</p>
                  {#if hostState[h.name] === "newer"}<button class="mini pri" onclick={() => (hostNewerAsk = h.name)}>{tt("hostnew.see")}</button>{:else if hostState[h.name] !== "outdated"}
                    <code>{hostLine(h.name)}{hostTry[h.name]?.n ? ` · ${tt("host.try", { n: hostTry[h.name].n + 1 })}` : ""}{hostTry[h.name]?.why ? `\n${hostTry[h.name].why.split("\n")[0].slice(0, 160)}` : ""}</code>
                  {/if}
                  <button disabled={hostState[h.name] === "connecting"} onclick={() => setHostOff(h.name, false)}>{tt("host.connectNow")}</button>
                </div>
              {/if}
              </div>
            </div>
            {#if ed && !ran[pane] && !draft[pane]}
              <!-- FR-59: Start panel: gone once a command runs or typing starts -->
              <div class="start" class:withhead={head}>
                {#if welcome && !askMode && pane === startHere}{@render welcomeCard("wcard")}{/if}
                <!-- FR-99 P1: the welcome card already holds the agent buttons and the folder: no second set under it -->
                <div class="scol" class:gone={welcome && !askMode && pane === startHere}>
                  <span class="wm">{tt("start.title")}</span>
                  {#if startProfiles.length}
                    <div class="starts">
                      {#each startProfiles as p (p.key)}
                        <button class="sbtn" onclick={() => swapToProfile(pane, p.id, p.account)}><span class="aico {p.agent}">{GLYPH[p.agent] ?? "›"}</span>{p.label}</button>
                      {/each}
                    </div>
                  {/if}
                  <div class="starts">
                    <button class="sbtn" onclick={() => startInFolder(pane)}>{@render icon("folder")} {tt("start.cd")}</button>
                    {#if pickable.length}
                      <button class="sbtn" onclick={(e) => popup(e, pickable.map((p) => [p.label, () => swapToProfile(pane, p.id, p.account, true)] as MItem))}
                        >{@render icon("history")} {tt("act.pickSession")}</button
                      >
                    {/if}
                  </div>
                </div>
              </div>
            {/if}
            {#if ed}
              <!-- FR-59: input editor; cursor and selection with the mouse, Enter runs, Tab/Esc to the terminal -->
              <div class="editor" class:withbar={bar}>
                <!-- Warp-style context: folder and branch, replacing the shell prompt -->
                <div class="ctx">
                  <button class="cchip" title={tt("ed.attachTip", { key: keyText("Cmd+V") })} aria-label={tt("chip.attach")}
                    onclick={async () => insertPaths(pane, await invoke<string[]>("pick_files").catch(() => [] as string[]))}>{@render icon("plus")}</button>
                  <!-- FR-59: klik = pemilih folder ala Warp -->
                  <button class="cchip dir" title="{tt('ed.cdTip')} · {meta[pane]?.cwd ?? ''}" onclick={() => openDirs(pane)}>
                    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M1.5 3.5h4l1.5 1.5h7.5v8h-13z" fill="none" stroke="currentColor" /></svg>
                    {short(meta[pane]?.cwd) || "~"}
                  </button>
                  {#if meta[pane]?.git?.repo && meta[pane].git.branch}
                    <span class="cchip">⎇ {meta[pane].git.branch}{meta[pane].git.files ? ` · ${ttn("chg.files", meta[pane].git.files)}` : ""}</span>
                  {/if}
                  <span class="ehint" class:off={!active || pane !== t.focus}>{simple ? tt("ed.hintS") : tt("ed.hint")}</span>
                </div>
                {#if dirs?.pane === pane}
                  <div class="mention complist acct dirs" role="listbox" aria-label={tt("ed.pickFolder")}>
                    <!-- svelte-ignore a11y_autofocus -->
                    <span class="dqw"><input class="dq" placeholder={tt("ed.findFolder")} bind:value={dirs.q} autofocus spellcheck="false" autocapitalize="off"
                      onkeydown={dirsKey} oninput={dirsInput} onblur={() => (dirs = null)} /><small>{tt("ed.inDir", { dir: short(dirs.dir) })}</small></span>
                    {#each dirItems as n, i (n)}
                      <button class="opt" class:on={i === dirs.sel} class:up={n === ".."} role="option" aria-selected={i === dirs.sel}
                        onpointerdown={(e) => e.preventDefault()} onclick={() => cdTo(n)}>
                        <span class="ico" aria-hidden="true">{#if n === ".."}↑{:else}{@render icon("folder")}{/if}</span>
                        <span>{n === ".." ? tt("ed.upTo", { name: dirs.dir.split("/").slice(-2, -1)[0] || "/" }) : n}</span><span class="keys">{i === dirs.sel ? tt("ed.cdHint") : ""}</span>
                      </button>
                    {/each}
                    {#if !dirItems.length}<span class="keys">{tt("ed.noFolder")}</span>{/if}
                    <button class="opt finder" onpointerdown={(e) => e.preventDefault()} onclick={cdFinder}>
                      <span class="ico" aria-hidden="true">{@render icon("folder")}</span><span>{tt("ed.finder")}</span><span></span>
                    </button>
                  </div>
                {/if}
                {#if comp?.pane === pane}
                  <!-- FR-59: daftar Tab ala Warp -->
                  <div class="mention complist" class:acct={comp.auto} role="listbox" aria-label={tt("ed.completions")}>
                    {#each comp.items as it, i (it.label)}
                      <button class="opt" class:on={i === comp.sel} role="option" aria-selected={i === comp.sel}
                        onpointerdown={(e) => e.preventDefault()} onclick={() => ((draft[pane] = it.insert), (comp = null))}>
                        {#if comp.auto}
                          <!-- FR-61 variant C (mockup-pilih-akun): name on top, small email/command below -->
                          <span class="ico claude" aria-hidden="true">{GLYPH.claude}</span>
                          <span class="two"><span>{it.label}</span><small>{it.kind}</small></span>
                          <span class="keys">{i === comp.sel ? "Tab" : ""}</span>
                        {:else}
                          <span class="ico" aria-hidden="true">{({ Folder: "▸", Perintah: "›", Branch: "⎇", Script: "▶" } as Record<string, string>)[it.kind] ?? "·"}</span>
                          <span>{it.label}</span>
                          <span class="keys">{tOr(`comp.${it.kind}`, it.kind)}</span>
                        {/if}
                      </button>
                    {/each}
                  </div>
                {/if}
                <!-- a clear input box: border + ❯, blue border on focus -->
                <div class="ebox">
                <span class="ps" aria-hidden="true">❯</span>
                <div class="ghostwrap">
                  <!-- gray suggestion from history; → accepts -->
                  <div class="ghost" aria-hidden="true"><span class="typed">{draft[pane] ?? ""}</span>{ghost(pane)}</div>
                <textarea bind:value={draft[pane]} rows={Math.min(6, (draft[pane] ?? "").split("\n").length)} data-editor={pane}
                  aria-label={tt("ed.aria", { name: meta[pane]?.name ?? "" })} spellcheck="false" autocapitalize="off" autocomplete="off"
                  placeholder={tt("ed.ph")}
                  onkeydown={(e) => editorKey(pane, e)} oninput={() => onEditorInput(pane)} onfocus={() => (t.focus = pane)}
                  onpaste={(e) => pasteToEditor(pane, e)}
                  oncopy={(e) => {
                    // ⌘C without a selection in the editor = copy the terminal selection (focus is always in the editor while it's shown)
                    const ta = e.currentTarget;
                    const sel = tiles[pane]?.selection();
                    if (ta.selectionStart === ta.selectionEnd && sel) (e.preventDefault(), e.clipboardData?.setData("text/plain", sel));
                  }}></textarea>
                </div>
                </div>
                {#if editorErr[pane]}<span class="err">{editorErr[pane]}</span>{/if}
              </div>
            {/if}
            {#if mention?.pane === pane}
              <!-- FR-57: @ list; Tab picks, ↑↓ moves, Esc closes, keep typing = the @ belongs to the agent -->
              <div class="mention" class:withbar={bar} class:withedit={mention.editor} role="listbox" aria-label={tt("men.aria")}>
                {#if !mentionItems.length && !openItems.length}
                  <!-- shown even when empty: without this @@ looks broken -->
                  <span class="keys">{targets.length ? tt("men.noMatch", { q: mention.q }) : tt("men.none")}</span>
                {/if}
                <!-- FR-119 pen 75: one section of open panes, agent icon, bold name, status in words, ↵ on the picked row -->
                {#if mentionItems.length}<span class="mhead">{tt("men.openHead")}</span>{/if}
                {#each mentionItems as r, i (r.pane)}
                  {@const ag = r.agent === "shell" ? (meta[r.pane]?.busy ?? "") : r.agent}
                  <button class="opt" class:on={i === mention.sel} role="option" aria-selected={i === mention.sel}
                    onpointerdown={(e) => e.preventDefault()} onclick={() => chooseMention(i)}>
                    <span class="ico {ag}" aria-hidden="true">{GLYPH[ag] ?? "›"}</span>
                    <span class="mname"><b>{mentionLabel(r.name, labels[r.pane], agentName(meta[r.pane]?.profile))}</b> <small>{stText(r.status) || r.status || ""}</small></span>
                    <span class="keys">{i === mention.sel ? "↵" : ""}</span>
                  </button>
                {/each}
                {#if openItems.length}<span class="mhead">{tt("men.newHead")}</span>{/if}
                {#each openItems as o, j (o.name)}
                  {@const i = mentionItems.length + j}
                  <button class="opt" class:on={i === mention.sel} role="option" aria-selected={i === mention.sel}
                    onpointerdown={(e) => e.preventDefault()} onclick={() => chooseMention(i)}>
                    <span class="ico {o.agent}" aria-hidden="true">{GLYPH[o.agent] ?? "›"}</span>
                    <span class="mname"><b>{o.label}</b> <small>{o.sub}</small></span>
                    <span class="keys">{i === mention.sel ? "↵" : ""}</span>
                  </button>
                {/each}
                {#if mentionItems.length || openItems.length}<span class="keys"
                    >{mention.picked ? tt("men.hintMore") : mention.inline ? tt("men.hintInline") : tt("men.hint")}</span
                  >{/if}
              </div>
            {/if}
            {#if lempar?.pane === pane}
              <div class="lempar" class:withbar={bar}>
                <span class="to">→ {lempar.name}</span>
                <!-- svelte-ignore a11y_autofocus -->
                <textarea bind:value={lempar.body} rows="2" autofocus aria-label={tt("men.msgAria", { name: lempar.name })} placeholder={tt("men.msgPh")}
                  spellcheck="false" autocapitalize="off"
                  onkeydown={(e) => {
                    if (e.key === "Enter" && !e.shiftKey) (e.preventDefault(), sendLempar());
                    if (e.key === "Escape") (e.preventDefault(), (lempar = null), tiles[pane]?.focus());
                  }}></textarea>
                {#if lempar.error}
                  <span class="err">{errText(lempar.error)}</span>
                  {#if lempar.error === "target_busy"}<button class="mini" onclick={() => sendLempar(true)}>{tt("men.force")}</button>{/if}
                {/if}
              </div>
            {/if}
            {#if meta[pane]?.login}
              <!-- FR-61: Gembala types nothing; the user logs in to Claude Code in this pane -->
              <div class="ended" class:withhead={head} role="status">
                <span class="etitle">{tt("pane.login", { name: meta[pane].login })} <code>/login</code></span>
                <span class="grow"></span>
                <button class="hb" aria-label={tt("common.close")} onclick={() => delete meta[pane].login}>×</button>
              </div>
            {/if}
            <!-- FR-56: finished agent session buttons live in the timeline block (pen screen 02), no banner above the pane -->
            {#if bar}
              <!-- FR-55: agent toolbar; chips without data (not a repo) are hidden -->
              <!-- unfocused pane in a split tab: toolbar content hidden (height stays, the terminal doesn't reflow), shown on hover -->
              <div class="bar" class:rest={split && !zoomed && pane !== t.focus}>
                {#if editing?.kind === "pane" && editing.id === String(pane)}
                  <!-- svelte-ignore a11y_autofocus -->
                  <input class="edit pname" bind:value={editing.value} onkeydown={(e) => e.key === "Enter" && saveEdit()} onblur={saveEdit} autofocus aria-label={tt("pane.name")} />
                {:else}
                  <button class="chip pname" title={tt("pane.renameTip")} ondblclick={() => (editing = { kind: "pane", id: String(pane), value: meta[pane]?.name ?? "" })}>{#if agentOf(pane)}<span class="aico {agentOf(pane)}">{GLYPH[agentOf(pane)]}</span>{/if}{paneLabel(pane)}</button>
                  {#if paneCode(pane)}
                    <!-- FR-105: Sederhana shows the profile name; the code (`shell-9`, the `gembala send` address) follows it, a click copies it -->
                    <button class="chip pcode" title={tt("pane.copyCode", { name: paneCode(pane) })} onclick={() => copy(paneCode(pane))}>{paneCode(pane)}</button>
                  {/if}
                {/if}
                {#if meta[pane]?.limit}<span class="chip lim" title={tt("limit.chipHint")}>{meta[pane].limit?.reset_at ? tt("limit.chipAt", { at: resetClock(meta[pane].limit?.reset_at ?? null) }) : tt("limit.chip")}</span>{/if}
                {#if acctOf(pane)}<span class="chip acc c-acc" title={tt("pane.accountTip")}>{acctOf(pane)}</span>{/if}
                {#if meta[pane]?.owner && agentOf(pane) === "claude"}<span class="chip rwarn" title={tt("pane.ownerTip", { name: meta[pane].owner.name })}>{tt("pane.owner", { name: meta[pane].owner.name })}</span>{/if}
                {#if meta[pane]?.roleWarn}<span class="chip rwarn" title={tt("pane.roleWarnTip")}>{tt("pane.roleWarn")}</span>{/if}
                {#each toolbar.left as c}{@render chip(c, pane, g)}{/each}
                <!-- FR-99 P4: the message box and "send to another agent" were only shortcuts; labelled doors now (icon only in a narrow pane) -->
                <button class="chip box c-task" title="{tt("chip.tasksTip")} {combo("msg.tasks")}" onclick={() => openDrawer("tasks")}>{@render icon("tasks")}<span class="cl">{tt("chip.tasks")}</span>{#if taskN} <span class="n">{taskN}</span>{/if}</button>
                <button class="chip box c-msg" title="{tt("chip.msgTip")} {combo("msg.drawer")}" onclick={() => openDrawer("msgs")}>{@render icon("mail")}<span class="cl">{tt("chip.msg")}</span>{#if msgData?.pending?.length} <span class="n">{msgData.pending.length}</span>{/if}</button>
                <button class="chip box c-send" title="{tt("chip.sendTip")} {combo("msg.compose")}" onclick={() => (compose = { to: targets[0]?.pane ?? null, body: "", force: false, error: "" })}>{@render icon("send")}<span class="cl">{tt("chip.send")}</span></button>
                {#if meta[pane]?.output}<button class="chip" onclick={() => (outputOf = pane)}>{tt("pane.output")}</button>{/if}
                {#if meta[pane]?.prev}<button class="chip" onclick={() => resumePrev(pane)}>{tt("pane.resumePrev", { agent: meta[pane].prev.agent })}</button>{/if}
                {#if meta[pane]?.sig && meta[pane].sig !== sig(meta[pane].profile)}
                  <button class="chip changed" onclick={() => relaunch(pane)}>{tt("pane.changed")}</button>
                {/if}
                <span class="grow"></span>
                {#each toolbar.right as c}{@render chip(c, pane, g)}{/each}
                <!-- FR-101 (5): narrow pane = chips give way (CSS container query on .bar); everything stays reachable here -->
                <button class="chip box c-more" aria-label={tt("chip.more")} onclick={(e) => popup(e, barMenu(pane, g))}>⋯</button>
              </div>
            {/if}
            {#if outputOf === pane}
              <OutputView {pane} onclose={() => (outputOf = null)} />
            {/if}
            {#if rich?.pane === pane}
              <!-- pen 04: titled card; attachments as chips, sent as quoted paths after the text -->
              {@const agName = cfg?.values.profiles.find((p) => p.agent === agentOf(pane))?.name}
              <div class="rich" role="dialog" aria-label={tt("chip.rich")} tabindex="-1" onkeydown={(e) => e.key === "Escape" && (e.preventDefault(), (rich = null))}>
                <div class="rhead"><b>{tt("chip.rich")}</b><span class="rto">{tt("rich.to", { name: meta[pane]?.name ?? "" })}{agName ? ` · ${agName}` : ""}</span><span class="n">{combo("pane.input.rich")}</span></div>
                <!-- svelte-ignore a11y_autofocus -->
                <textarea
                  bind:value={rich.text}
                  autofocus
                  rows="4"
                  aria-label="Rich Input"
                  placeholder={tt("rich.ph")}
                  spellcheck="false"
                  autocapitalize="off"
                  onpaste={(e) => pasteToEditor(pane, e, (p) => addRichFiles([p]))}
                  onkeydown={(e) => {
                    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) (e.preventDefault(), sendRich());
                  }}
                ></textarea>
                {#if rich.files?.length}
                  <div class="rfiles">
                    {#each rich.files as f (f)}
                      <span class="rfile" title={f}>{@render icon("file")}{f.split("/").pop()}<button aria-label={tt("set.tb.remove", { chip: f.split("/").pop() ?? "" })}
                          onclick={() => rich && (rich.files = rich.files?.filter((x) => x !== f))}>×</button></span>
                    {/each}
                  </div>
                {/if}
                {#if rich.error}<span class="rerr">{errText(rich.error, rich.args)}</span>{/if}
                <div class="rfoot">
                  <button class="mini" onclick={async () => addRichFiles(await invoke<string[]>("pick_files").catch(() => []))}>{tt("rich.attach")}</button>
                  {#if !simple}<span class="rhint">{tt("rich.ctxHint")}</span>{/if}
                  <span class="rhint">{tt("rich.hint")}</span>
                  <button class="mini pri" onclick={sendRich}>{tt("common.send")} <span class="keys">Enter</span></button>
                </div>
              </div>
            {/if}
          {/if}
          {#if shared[pane] && sharePane !== pane && stat(pane) !== "blocked" && !cardsFor(pane).length && !closesFor(pane).length && !asleep[pane] && !dead[pane]}
            <!-- FR-131 (pen 318): above the agent's own input box, takes no focus; anything that waits for the user goes first -->
            {@const f = shared[pane][0]}
            {@const other = f.who.find((c) => c.pane !== pane)}
            <div class="cards calm">
              <div class="card both" role="status">
                <span class="bico"><Icon name="files" size={16} /></span>
                <div class="btxt">
                  <b>{tt(other?.sure === false ? "share.cardGuess" : "share.card", { name: other ? shareName(other.pane) : "" })}</b>
                  <code>{f.path}</code>
                  <span>{f.overlap.length ? tt("share.lines", { lines: spans(f.overlap, tt("share.to")) }) : tt(f.who.some((c) => !c.ranges.length) ? "share.unknown" : "share.calm")}{#if shared[pane].length > 1}{" "}{ttn("share.more", shared[pane].length - 1)}{/if}</span>
                  <span class="acts">
                    <button class="mini pri" onclick={() => openShared(pane)}><Icon name="send" size={13} />{tt("share.tell")}</button>
                    <button class="mini look" onclick={() => openShared(pane)}>{tt("share.look")}</button>
                    <span class="grow"></span>
                    <button class="mini" onclick={() => muteShared(pane, f.path)}>{tt("share.mute")}</button>
                  </span>
                </div>
              </div>
            </div>
          {/if}
          {#if cardsFor(pane).length || closesFor(pane).length}
          <!-- FR-98 bug, FR-99 P2: one stack per pane. The front card is whole (the longest waiting, unless "Lihat" picked
               another); the rest fold to a line with its summary, so two waiting cards never hide each other. -->
          {@const stack = frontCard(cardsFor(pane), cardPick[pane])}
          <div class="cards">
            {#if cardsFor(pane).length > 1}
              <div class="cnt">{tt("card.count", { n: cardsFor(pane).length })}<small>{tt("card.countHint")}</small></div>
            {/if}
            {#if stack.front?.kind === "report" && stack.front.r}
              {@const r = stack.front.r}
              <!-- FR-100: an agent drafted a GitHub issue; nothing is sent until the user opens it and presses Submit on GitHub -->
              <div class="card offer" role="alert">
                <span>{tt("rep.card", { from: r.from })} <b>{r.title}</b></span>
                <span class="sub">{tt("rep.cardSub")}</span>
                <span class="acts">
                  <button class="mini" onclick={() => call("report.discard", { id: r.id }).then(refreshMsgs)}>{tt("rep.discard")}</button>
                  <button class="mini pri" onclick={() => (reportDraft = { title: r.title, body: r.body, from: r.from, id: r.id })}>{tt("rep.review")}</button>
                </span>
              </div>
            {:else if stack.front?.kind === "limit" && meta[pane]?.limit}
              {@const lim = meta[pane].limit!}
              <!-- FR-93: the agent said it hit a limit; the queue waits, and the user picks what happens next (never automatic, C-9) -->
              <!-- FR-119 pen 92: amber card, the three ways on as option cards -->
              <div class="card limit" role="alert">
                <span class="chead">⌛ <b>{tt("limit.title", { agent: agentName(meta[pane].profile) })}</b></span>
                <small>{lim.reset_at ? tt("limit.when", { at: resetClock(lim.reset_at) }) : tt("limit.whenUnknown")}</small>
                {#if lim.queued}<b class="lheld">{tt("limit.heldShort", { n: lim.queued })}</b>{/if}
                <!-- pen 92: what is held, sender and a short preview (the daemon's redacted 80 characters) -->
                {#if lim.held?.length}<div class="lmsgs">{#each lim.held as h (h.id)}<span><small>{tt("limit.heldFrom", { from: h.from || tt("limit.heldYou") })}</small> {h.preview}</span>{/each}</div>{/if}
                <span class="lopts">
                  <!-- no reset time from the agent = nothing to wait for, so no "send at reset" (user decision 15 Nov) -->
                  {#if lim.reset_at || lim.at_reset}<button class="lopt" class:on={lim.at_reset} onclick={() => limitAct(pane, "reset")}><b>⏱ {lim.at_reset ? tt("limit.atResetOn") : tt("limit.atReset")}</b><small>{lim.reset_at ? tt("limit.atResetSub", { at: resetClock(lim.reset_at) }) : ""}</small></button>{/if}
                  <button class="lopt" onclick={() => limitAct(pane, "retry")}><b>↻ {tt("limit.retry")}</b><small>{tt("limit.retrySub")}</small></button>
                  <!-- TECH 80: pen 93 dialog with a summary the user edits -->
                  <button class="lopt" onclick={() => limitHand(pane)}><b>↪ {tt("limit.move")}</b></button>
                </span>
              </div>
            {:else if stack.front?.kind === "login" && meta[pane]?.loginStep}
              <!-- FR-32: logged out; the command is only shown as text, Gembala never runs a login -->
              <!-- FR-119 pen 111: amber card, the command in a field with its copy button -->
              <div class="card login" role="alert">
                <span class="chead">⇥ <b>{tt("login.title", { agent: agentName(meta[pane].profile) })}</b></span>
                <small>{tt("login.body")}</small>
                <span class="lcmd"><code>{meta[pane].loginStep}</code><button class="mini" onclick={() => copy(meta[pane].loginStep ?? "")} aria-label={tt("login.copy")}>⧉</button></span>
              </div>
            {:else if stack.front?.kind === "offer"}
              <!-- FR-99 P1: the sentence went to zsh; offer it to an agent instead -->
              <!-- FR-119 pen 96: agent icon, the question, and the sentence that went to the shell -->
              <div class="card offer" role="alert">
                {#if offerAgent}<span class="aico {offerAgent.agent}">{GLYPH[offerAgent.agent] ?? "›"}</span>{/if}
                <span class="otxt"><b>{offerAgent ? tt("offer.ask", { name: offerAgent.name }) : tt("offer.noAgent")}</b><small>{offer[pane] ?? ""}</small></span>
                <span class="acts">
                  <button class="mini" onclick={() => dismissOffer(pane)}>{offerAgent ? tt("offer.no") : tt("common.close")}</button>
                  <button class="mini pri" onclick={() => sendOffer(pane)}>{offerAgent ? tt("offer.send") : tt("offer.install")}</button>
                </span>
              </div>
            {:else if stack.front?.kind === "message" && stack.front.m}
              {@const m = stack.front.m}
              <!-- FR-12: card near the target pane; click only (Enter doesn't approve by accident). No message id on screen. -->
              <div class="card need" role="alertdialog" aria-label={tt("msg.pending")}>
                <span class="chead">✋ <b>{simple ? tt("card.msgSimple", { from: whoOf(m.from), to: whoOf(m.to) }) : tt("card.msgFull", { from: m.from, to: m.to })}</b></span>
                <blockquote>{m.body}</blockquote>
                <span class="acts">
                  <small>{tt("card.approveNote", { to: simple ? whoOf(m.to) : m.to })}</small>
                  <button class="mini" onclick={() => call("msg.reject", { id: m.id }).then(refreshMsgs)}>{tt("msg.reject")}</button>
                  <button class="mini pri" onclick={() => call("msg.approve", { id: m.id }).then(refreshMsgs)}>{tt("msg.approve")}</button>
                </span>
              </div>
            {:else if stack.front?.kind === "open" && stack.front.o}
              {@const o = stack.front.o}
              {@const openAgent = agentForOpen(o)}
              <!-- FR-75 (pen screen 15): the same card for every agent; "Buka dan kirim" opens it in this tab -->
              <!-- FR-119 pen 74: amber card (it waits for the user), a short headline, the asker's line underneath -->
              <div class="card need" role="alertdialog" aria-label={tt("open.title", { who: openWho(o) })}>
                <span class="chead">✋ <b>{tt("open.head", { who: openWho(o) })}</b></span>
                <small>{simple ? tt("open.askSimple", { from: whoOf(o.from), who: openWho(o) }) : tt("open.ask", { from: o.from, who: openWho(o) })}</small>
                <blockquote>{o.body}</blockquote>
                {#if ["claude", "codex", "omp", "opencode", "gemini", "commandcode", "agy"].includes(openAgent ?? "")}
                  <div class="sub"><span>{tt("open.modelEffort")}</span>
                    {#if modelsForOpen(o).length}
                      <select aria-label={tt("open.modelEffort")} value={modelsForOpen(o).some((m) => m.id === o.model) ? o.model : ""} onchange={(e) => (o.model = e.currentTarget.value)}>
                        <option value="">{tt("set.acc.default.opt")}</option>{#each modelsForOpen(o) as model (model.id)}<option value={model.id}>{model.label}</option>{/each}
                      </select>
                    {/if}
                    <input aria-label={tt("set.acc.modelAria", { name: openWho(o) })} value={o.model} placeholder={tt("open.customModel")} oninput={(e) => (o.model = e.currentTarget.value)} />
                    {#if ["claude", "codex", "omp", "commandcode", "agy"].includes(openAgent ?? "")}
                      <select aria-label={tt("open.effort")} bind:value={o.effort}>
                        <option value="">{tt("set.acc.default.opt")}</option>{#each openEfforts as effort (effort)}<option value={effort}>{effort}</option>{/each}
                      </select>
                    {:else}
                      <span>{tt("open.effortUnsupported", { agent: openAgent ?? o.profile })}</span>
                    {/if}
                  </div>
                {:else}
                  <span class="sub">{tt("open.modelUnsupported", { agent: openAgent ?? o.profile })}</span>
                {/if}
                <span class="sub" title={o.cwd}>{simple ? tt("open.whereSimple", { cwd: short(o.cwd) }) : tt("open.where", { cwd: short(o.cwd) })}</span>
                {#if meta[o.from_pane]?.git?.root}
                  <label class="sub"><input type="checkbox" bind:checked={o.worktree} /> {tt("open.worktree")}</label>
                {/if}
                <span class="acts">
                  {#if installedAgent(o.profile)}<button class="mini" onclick={() => call("open.reject", { id: o.id }).then(refreshMsgs)}>{tt("msg.reject")}</button>
                  {:else}<span class="sub">{tt("open.notInstalled", { name: openWho(o) })}</span>
                    <button class="mini" onclick={() => findInstalled(true)}>{tt("wel.recheck")}</button>{/if}
                  {#if installedAgent(o.profile)}<button class="mini pri" onclick={() => approveOpen(o)}>{simple ? tt("open.goSimple") : tt("open.go")}</button>{/if}
                </span>
              </div>
            {/if}
            {#each stack.rest as c (c.id)}
              <div class="peek">
                <span class="dot {c.kind === "open" || c.kind === "message" ? "approve" : "blocked"}" aria-hidden="true"></span>
                <span class="psum">{peekText(c)}</span>
                <button class="mini" onclick={() => (cardPick[pane] = c.id)}>{tt("need.act.see")}</button>
              </div>
            {/each}
            {#each closesFor(pane) as c (c.id)}
              <!-- FR-86: an agent asked to close another pane. Only this card closes it (4 Nov: it used to type "/exit" into it) -->
              <div class="card" role="alertdialog" aria-label={tt("close.reqTitle", { from: c.from, name: c.target })}>
                <b>{tt("close.reqTitle", { from: c.from, name: c.target })}</b>
                <span class="sub">{tt("close.reqAsk")}</span>
                {#if c.status === "working" || c.status === "blocked"}
                  <span class="sub">{tt(c.status === "working" ? "close.reqBusy" : "close.reqBlocked")}</span>
                {/if}
                <span class="acts">
                  <button class="mini" onclick={() => call("close.reject", { id: c.id }).then(refreshMsgs)}>{tt("close.reqStay")}</button>
                  <button class="mini danger" onclick={() => call("close.approve", { id: c.id }).then(refreshMsgs)}>{tt("close.reqGo")}</button>
                </span>
              </div>
            {/each}
          </div>
          {/if}
          {#if confirm?.pane === pane}
            <div class="confirm ask" role="alertdialog" aria-label={tt("close.aria")}>
              <b class="ctitle">{tt("close.title", { name: confirm.what === "pane" ? meta[pane]?.name || "pane" : confirm.what })}</b>
              <span>{tt("close.running1")} <b>{confirm?.name}</b>{tt("close.running2")}</span>
              <span class="acts">
                <button class="mini" onclick={() => (confirm = null)}>{tt("common.cancel")} <span class="keys">Esc</span></button>
                <button class="mini danger" onclick={() => { confirm?.close.forEach((p) => call("pane.close", { pane: p }).catch(() => {})); confirm = null; }}>{tt("common.close")} <span class="keys">Enter</span></button>
              </span>
            </div>
          {/if}
        </div>
      {/each}
    {/each}
  {/each}
  {#each lines as d (d.path)}
    <div
      class="divider {d.dir}"
      style:left={d.dir === "row" ? pct(d.at) : pct(d.rect.x)}
      style:top={d.dir === "row" ? pct(d.rect.y) : pct(d.at)}
      style:width={d.dir === "row" ? "0" : pct(d.rect.w)}
      style:height={d.dir === "row" ? pct(d.rect.h) : "0"}
      onpointerdown={(e) => drag(d, e)}
      ondblclick={() => tab && (tab.tree = setRatio(tab.tree, d.path, 0.5))}
      title={tt("main.dividerTip")}
      role="separator"
      aria-orientation={d.dir === "row" ? "vertical" : "horizontal"}
    ></div>
  {/each}
  {#each gridOwner && !single ? gridDivs : [] as l (l.axis)}
    <div
      class="divider {l.axis === 'x' ? 'row' : 'col'}"
      style:left={pct(l.x)}
      style:top={pct(l.y)}
      style:width={l.axis === "x" ? "0" : pct(l.len)}
      style:height={l.axis === "x" ? pct(l.len) : "0"}
      onpointerdown={(e) => dragGrid(l, e)}
      ondblclick={() => gridOwner && (gridOwner.gridRatio = { ...gridRatio(gridOwner.gridRatio), [l.axis]: 0.5 })}
      title={tt("main.dividerTip")}
      role="separator"
      aria-orientation={l.axis === "x" ? "vertical" : "horizontal"}
    ></div>
  {/each}
  {#if upgrade}
    <div class="confirm ask" role="alertdialog" aria-label={tt("up.aria")}>
      <b class="ctitle">{tt("up.title")}</b>
      <span>{tt("up.versions", { daemon: upgrade.daemon, app: upgrade.app })}</span>
      <span>{ttn("up.panes", upgrade.panes)}</span>
      <span class="acts">
        <button class="mini" onclick={() => (upgrade = null)}>{tt("up.later")}</button>
        <button class="mini pri" onclick={() => ((upgrade = null), call("daemon.stop").catch(() => {}))}>{tt("up.restart")}</button>
      </span>
    </div>
  {/if}
  {#if reconnecting}
    <div class="paused reconn" role="status">{tt("main.reconnecting")}</div>
  {/if}
  {#if msgData?.paused}
    <div class="paused" role="status">{tt("main.paused", { key: combo("msg.stop") })}</div>
  {/if}
  {#if flow && ws && runs[ws.id]}
    <HarnessFlow snap={runs[ws.id]} has={(p: number) => !!meta[p]} onchange={(s: Snap) => onRun(s)} onjump={jumpTo} onchanges={(p: number, draft?: string) => ((flow = false), (commitDraft = draft ? { pane: p, text: draft } : null), showChanges(p))} onrecipe={(id: string) => ((flow = false), openRecipeTab(id))} onclose={() => (flow = false)} {simple} {agentName} />
  {/if}
  {#if newTask && ws}
    <NewTask
      ws={{ id: ws.id, name: ws.name }}
      cwd={absPath(meta[tab?.focus ?? -1]?.cwd ?? ws.root)}
      brief={ws.brief}
      first={newTaskText}
      agents={installed}
      {simple}
      names={Object.fromEntries((cfg?.values.profiles ?? []).filter((p) => p.agent !== "shell").map((p) => [p.agent, `${GLYPH[p.agent] ?? ""} ${p.name}`.trim()]))}
      ontemplate={(task: string) => ((newTask = false), openTemplate(at.ws, task))}
      onclose={() => (newTask = false)}
      onstarted={(s: Snap) => {
        if (ws.id === s.workspace && (owner ?? tab)) runOwner[s.run] = (owner ?? tab)!.id;
        newTask = false;
        drawer = false;
        onRun(s);
        flow = true;
      }}
      onmanual={startManual}
      onrecipe={(id: string) => ((newTask = false), openRecipeTab(id))}
    />
  {/if}
  {#if reportDraft}
    {@const d = reportDraft}
    <Report draft={d} version={appVer} mode={simple ? "Simple" : "Full"} home={homePath} onclose={() => (reportDraft = null)}
      onsent={() => ((reportDraft = null), d.id && call("report.discard", { id: d.id }).then(refreshMsgs))} />
  {/if}
  {#if drawer && drawerTab === "tasks"}
    <Tasks tasks={taskData} msgCount={msgData?.pending?.length ?? 0} {simple} width={drawerW} right={changes ? panelW : 0} person={whoOf} ago={(at) => ago(now - at * 1000)} clock={(at) => resetClock(at)}
      onchange={refreshMsgs} onclose={() => (drawer = false)} onmsgs={() => openDrawer("msgs", false)} onjump={jumpTo} onflow={() => ((drawer = false), (flow = true))} />
  {:else if drawer}
    <Messages data={msgData} {rows} models={modelsForOpen} efforts={openEfforts} agentOf={agentForOpen} onchange={refreshMsgs} onclose={() => (drawer = false)} onopen={approveOpen} canWorktree={(o: any) => !!meta[o.from_pane]?.git?.root} onreport={(r: any) => (reportDraft = { title: r.title, body: r.body, from: r.from, id: r.id })} who={openWho}
      person={whoOf} {simple} width={drawerW} right={changes ? panelW : 0} taskCount={taskN} ontasks={() => openDrawer("tasks", false)} />
  {/if}
  {#if compose}
    <div class="confirm compose" role="dialog" aria-label={tt("cmp.title")}>
      <b>{tt("cmp.title")}</b>
      <div class="targets" role="listbox" aria-label={tt("cmp.targets")}>
        {#each targets as r (r.pane)}
          <button class="opt" class:on={compose.to === r.pane} role="option" aria-selected={compose.to === r.pane} onclick={() => compose && (compose.to = r.pane)}>
            <span class="dot {r.status}"></span>
            <span>{mentionLabel(r.name, labels[r.pane], agentName(meta[r.pane]?.profile))}</span>
            <span class="keys">{simple ? "" : `${r.agent === "shell" ? (meta[r.pane]?.busy ?? "shell") : r.agent} · `}{stText(r.status) || r.status || "?"}</span>
          </button>
        {:else}
          <span class="keys">{tt("cmp.none")}</span>
        {/each}
      </div>
      <!-- svelte-ignore a11y_autofocus -->
      <textarea bind:value={compose.body} rows="5" autofocus aria-label={tt("cmp.body")} placeholder={tt("cmp.bodyPh")} spellcheck="false" autocapitalize="off"
        onkeydown={(e) => e.key === "Enter" && mod(e) && sendCompose()}></textarea>
      <label class="inline"><input type="checkbox" bind:checked={compose.force} /> {tt("cmp.force")}</label>
      {#if compose.error}<span class="err">{errText(compose.error)}</span>{/if}
      <span class="acts"><button class="mini" onclick={() => (compose = null)}>{tt("common.cancel")}</button> <button class="mini" onclick={sendCompose}>{tt("common.send")} {keyText("Cmd+Enter")}</button></span>
    </div>
  {/if}
      {#if changes}
    <Changes status={meta[changes.pane]?.git} diff={changes.diff} width={panelW} onwidth={(w: number) => (panelW = w)}
      pname={meta[changes.pane]?.name ?? ""} {simple} tabName={tabNameOf(changes.pane)} turns={changes.turns ?? []} turn={changes.turn ?? null} ask={changes.ask ?? null}
      onturn={pickTurn} onrestore={askRestore} onconfirm={doRestore} oncancel={() => changes && (changes.ask = null)}
      act={changes.act ?? null} onact={askFiles} onactdo={doFiles} onactcancel={() => changes && (changes.act = null)}
      onreload={() => changes && loadChanges(changes.pane)} onmd={(path: string) => changes && openMd(changes.pane, path)} onclose={() => (changes = null)}
      host={hostOf(changes.pane) ? hostName(changes.pane) : ""} cut={paneCut(changes.pane)} />
  {/if}
  {#if reviewOpen}
    <ReviewPage items={reviews} left={sidebar ? sideWidth : 0} {now} working={Object.keys(meta).filter((p) => stat(Number(p)) === "working").length} {simple} bind:notes={reviewNotes}
      nameOf={(i) => (i.alive && i.pane !== null ? shareName(i.pane) : i.name)} wsOf={reviewWs} branchOf={(i) => (i.pane !== null && meta[i.pane]?.git?.branch) || ""}
      onpane={(p) => ((reviewOpen = false), jumpTo(p))} onsay={say} onclose={() => (reviewOpen = false)} />
  {/if}
  {#if sharePane !== null && !dead[sharePane] && !mdPanel && !folderPanel && !changes}
    {@const sp = sharePane}
    <SharedFiles pane={sp} rev={shared[sp]} branch={meta[sp]?.git?.branch ?? ""} width={panelW} {now} nameOf={shareName} agentOf={paneAgent} {ago}
      onmute={(path) => muteShared(sp, path)} onsplit={() => ((sharePane = null), jumpTo(sp), openWorktree())} onsend={tellShared} onclose={() => (sharePane = null)} />
  {/if}
  {#if mdPanel}
    <MdPanel pane={mdPanel.pane} path={mdPanel.path} width={mdEditing ? Math.min(innerWidth * 0.7, 900) : panelW} raw={mdRaw} switchAsk={mdSwitchAsk} onswitch={(choice: "save" | "discard" | "cancel", save: () => Promise<boolean>, discard: () => void) => resolveMdSwitch(choice, save, discard)} onmode={(edit: boolean) => (mdEditing = edit)} onraw={() => (mdRaw = !mdRaw)} ondirty={(dirty: boolean) => (mdDirty = dirty)} onopen={(path: string) => openMd(mdPanel!.pane, path)} onsend={() => mdPanel && attach(mdPanel.pane, [mdPanel.path], true)} onclose={() => ((mdPanel = null), (mdRaw = false), (mdEditing = false))} />
  {:else if folderPanel && !dead[folderPanel.pane]}
    {@const fp = folderPanel}
    <FolderPanel pane={fp.pane} host={hostOf(fp.pane) ? hostName(fp.pane) : null} cwd={meta[fp.pane]?.cwd ?? ""} dir={fp.dir} width={panelW}
      onnav={(dir: string | null) => (folderPanel = { pane: fp.pane, dir })} onopen={(path: string) => openMd(fp.pane, path)}
      onsend={(path: string) => attach(fp.pane, [path], true)} onclose={() => (folderPanel = null)} />
  {/if}
  {#if mdPicker && tab}<div class="md-picker-backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && (mdPicker = false)}><div class="md-picker-dialog" role="dialog" aria-modal="true" aria-label={tt("md.open")}><form class="md-picker" onsubmit={(e) => { e.preventDefault(); const path = mdPickerPath.trim(); mdPicker = false; if (path) openMd(tab!.focus, path); }}><label for="md-picker-path">{tt("md.pathAsk")}</label><input id="md-picker-path" bind:value={mdPickerPath} onkeydown={(e) => e.key === "Escape" && (mdPicker = false)} /><div><button type="button" onclick={() => (mdPicker = false)}>{tt("common.cancel")}</button><button type="submit">{tt("md.open")}</button></div></form></div></div>{/if}
  {#if cfg?.errors.length && cfgSeen !== JSON.stringify(cfg.errors)}
    <!-- FR-42 / pen 13: a broken config is visible without opening Settings; dismissed until the errors change -->
    <div class="confirm ask warn" role="alert">
      <b class="ctitle">{tt("main.cfgErrors")}</b>
      {#each cfg.errors as e}<code class="url">{errText(e)}</code>{/each}
      <span class="acts">
        <button class="mini" onclick={() => cfg && (cfgSeen = JSON.stringify(cfg.errors))}>{tt("common.close")}</button>
        <button class="mini" onclick={() => cfg && ((cfgSeen = JSON.stringify(cfg.errors)), (settingsOpen = true))}>{tt("main.openSettings")}</button>
      </span>
    </div>
  {/if}
  {#if renameError}
    <div class="confirm" role="alert">
      <span>{renameError}</span>
      <button class="mini" onclick={() => (renameError = "")}>{tt("common.ok")}</button>
    </div>
  {/if}
  {#if wsAsk}
    <div class="confirm ask" role="alertdialog" aria-label={tt("wsdel.aria")}>
      <b class="ctitle">{tt("wsdel.title", { name: wss[wsAsk.wi]?.name ?? "" })}</b>
      <span>{ttn("wsdel.busy", wsAsk.busy, { name: wss[wsAsk.wi]?.name ?? "" })}</span>
      <span class="acts">
        <button class="mini" onclick={() => (wsAsk = null)}>{tt("common.cancel")} <span class="keys">Esc</span></button>
        <button class="mini danger" onclick={() => wsAsk && removeWorkspace(wsAsk.wi)}>{tt("common.delete")} <span class="keys">Enter</span></button>
      </span>
    </div>
  {/if}
  {#snippet welcomeCard(cls: string)}
    <!-- FR-43 / FR-99 P1: every agent found is a button that opens it; none found = how to install each (no fake "Start") -->
    {@const found = (welcome ?? []).filter((a) => a.installed)}
    <div class="{cls} welcome" role="dialog" aria-label={tt("wel.aria")}>
      <span class="whead">
        <b class="wtitle">{found.length ? (simple ? tt("wel.ask") : tt("wel.found")) : tt("wel.noneTitle")}</b>
        <button class="mini wx" aria-label={tt("common.close")} onclick={() => (welcome = null)}>×</button>
      </span>
      {#if found.length}
        {#if simple}<span class="wm">{tt("wel.askSub")}</span>{/if}
        {#each found as a, i (a.agent)}
          <button class="wopen" class:pri={i === 0} onclick={() => openAgent(a.agent)}
            ><span class="aico {a.agent}">{GLYPH[a.agent] ?? "›"}</span>{tt("wel.open", { name: a.name })}{#if !simple}<span class="wver" class:untested={!a.tested}
                >{a.version ?? ""}{a.tested ? "" : ` · ${tt("set.agent.notTried")}`}</span
              >{/if}</button
          >
        {/each}
        {#if startHere !== null}
          <!-- FR-99 P1: where the agent will work, instead of the Start panel's folder chip -->
          {@const dir = meta[startHere]?.cwd ?? ""}
          <span class="wrow wdir" title={dir}>{tt("wel.folder", { name: dir.split("/").filter(Boolean).pop() ?? "~" })}<button class="mini" onclick={() => startHere !== null && startInFolder(startHere)}>{tt("hn.pick")}</button></span>
        {/if}
        {#if !simple}
          <span class="wrow"><kbd class="wkey">{combo("tab.search")}</kbd>{tt("wel.p")}</span>
          <span class="wrow"><kbd class="wkey">{tt("wel.boxKey")}</kbd>{tt("wel.box")}</span>
          <span class="wrow"><kbd class="wkey">@@</kbd>{tt("wel.at")}</span>
        {/if}
      {:else}
        <span class="wm">{tt("wel.noneSub")}</span>
        <!-- FR-119 pen 95: one agent open with its command, the rest one row each; the less common ones behind the footer line -->
        {@const all = [...(welcome ?? [])].sort((a, b) => Number(b.agent === "agy") - Number(a.agent === "agy"))}
        {@const main = all.filter((a) => MAIN_AGENTS.includes(a.agent))}
        {@const rest = all.filter((a) => !MAIN_AGENTS.includes(a.agent))}
        <div class="wacc">
          {#each welMore ? all : main as a (a.agent)}
            {@render installRow(a, a.agent === (welOpen ?? (welMore ? all : main)[0]?.agent))}
          {/each}
        </div>
        <span class="wfoot">
          {#if rest.length && !welMore}<button class="wlink" onclick={() => (welMore = true)}>{tt("wel.more", { names: rest.map((a) => a.name).join(", ") })}</button>{:else}<span></span>{/if}
          <button class="mini" onclick={redetect}>↻ {installing ? tt("wel.checking") : tt("wel.recheck")}</button>
        </span>
      {/if}
    </div>
  {/snippet}
  <!-- FR-99 P1: one agent that isn't installed: type its install command into a new terminal tab (the user presses Enter), copy it, or read the official guide -->
  {#snippet installRow(a: Agent, open: boolean)}
    <div class="winst" class:open>
      <span class="wrow inst">
        <span class="aico {a.agent}">{GLYPH[a.agent] ?? "›"}</span>
        <span class="grow">{a.name}<small>{a.agent === "gemini" ? tt("wel.geminiLoginHint") : tOr(`wel.desc.${a.agent}`, "")}</small></span>
        {#if !open}<button class="mini" disabled={!a.install} onclick={() => (welOpen = a.agent)}>{tt("wel.installShort")}</button>{/if}
      </span>
      {#if open}
        <span class="wcmdrow"><code class="wcmd">{a.install}</code><button class="mini" disabled={!a.install} aria-label={tt("wel.copy")} onclick={() => navigator.clipboard?.writeText(a.install).catch(() => {})}>⧉</button></span>
        <span class="wrow">
          <button class="mini pri" disabled={!a.install} onclick={() => installInTerminal(a)}>›_ {tt("wel.install")}</button>
          {#if GUIDE[a.agent]}<button class="mini" onclick={() => (linkAsk = GUIDE[a.agent])}>↗ {tt("wel.guide")}</button>{/if}
        </span>
        <small class="wnote">{tt(a.install.startsWith("npm") ? "wel.noteNpm" : "wel.noteBrew")}</small>
      {/if}
    </div>
  {/snippet}
  <!-- FR-97: asked once while ui.mode is "ask"; a click picks, Esc = Full and it isn't asked again -->
  {#if askMode}
    <!-- FR-119 pen 94: a full page with a preview of each mode -->
    <div class="modeq" role="dialog" aria-label={tt("mode.ask")}>
      <h1>{tt("mode.ask")}</h1>
      <p class="msub">{tt("mode.askSub")}</p>
      <div class="mcards">
        <div class="mcard">
          <div class="mpv term" aria-hidden="true">
            <span class="ok">~/gembala&nbsp;&nbsp;main</span>
            <span>❯ cargo test -p core</span>
            <span class="dim">&nbsp;&nbsp;test result: ok. 48 passed</span>
            <span>❯ claude --model opus</span>
            <span class="cc">✳ Claude Code · Opus</span>
            <span>● Read(requirements/BRD.md)</span>
          </div>
          <b>{tt("mode.full")}</b>
          <small>{tt("mode.fullSub")}</small>
          <button class="mbtn" onclick={() => setMode("full")}>{tt("mode.fullBtn")}</button>
        </div>
        <div class="mcard">
          <div class="mpv easy" aria-hidden="true">
            <b>{tt("mode.pvTitle")}</b>
            <small>{tt("mode.pvSub")}</small>
            <span class="pvb">{@render icon("mail")}{tt("mode.pvMsg")}</span>
            <span class="pvb">{@render icon("file")}{tt("mode.pvDiff")}</span>
            <span class="pvb">{@render icon("bell")}{tt("mode.pvAnswer")}</span>
          </div>
          <b>{tt("mode.simple")}</b>
          <small>{tt("mode.simpleSub")}</small>
          <button class="mbtn" onclick={() => setMode("simple")}>{tt("mode.simpleBtn")}</button>
        </div>
      </div>
      <p class="msub">{tt("mode.same")}</p>
    </div>
  {/if}
  <!-- with the Start panel showing, the card sits above it inside the pane (pen 01) -->
  {#if welcome && !askMode && startHere === null}{@render welcomeCard("confirm")}{/if}
  {#if linkAsk}
    <div class="confirm ask" role="alertdialog" aria-label={tt("link.aria")}>
      <b class="ctitle">{tt("link.title")}</b>
      <code class="url">{linkAsk}</code>
      <span class="acts">
        <button class="mini" onclick={() => (linkAsk = "")}>{tt("common.cancel")} <span class="keys">Esc</span></button>
        <button class="mini" onclick={openLink}>{tt("common.open")} <span class="keys">Enter</span></button>
      </span>
    </div>
  {/if}
  {#if tpl}
    <!-- FR-13: role template dialog (pen screen 17) -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div class="confirm tpldlg" role="dialog" aria-label={tt("tpl.title")} tabindex="-1" onkeydown={(e) => e.key === "Escape" && (tpl = null)}>
      <span class="thd"><b>{tt("tpl.title")}</b><button class="mini" onclick={() => (tpl = null)} aria-label={tt("common.close")}>×</button></span>
      <span class="m">{tt("tpl.sub")}</span>
      <div class="tpls">
        {#each TEMPLATES as t, i (t.key)}
          <button class="tplc" class:on={tpl.t === i} onclick={() => pickTemplate(i)}><span>{tt(`tpl.${t.key}` as Key)}</span><span class="m">{tt(`tpl.${t.key}Desc` as Key)}</span></button>
        {/each}
      </div>
      <label class="tpltask">{tt("tpl.task")}
        <textarea class="edit" bind:value={tpl.task} rows="2" maxlength="4000" placeholder={tt("tpl.taskPh")}></textarea>
        <small class="m">{tt("tpl.taskSub")}</small>
      </label>
      <!-- FR-119 pen 73: one row per role: agent icon, role and pane name, its limit underneath, agent picker on the right -->
      <b class="rhead">{tt("tpl.who")}</b>
      <div class="roles">
        {#each tpl.rows as r, i (i)}
          {@const lim = limitOf(r.role, r.prof)}
          {@const ag = startProfiles[r.prof]?.agent ?? ""}
          <div class="rrow">
            <span class="aico {ag}" aria-hidden="true">{GLYPH[ag] ?? "›"}</span>
            <span class="rwho">
              <span class="rtop"><b>{roleLabel(r.label)}</b><input class="rname" bind:value={r.name} aria-label={tt("pane.name")} spellcheck="false" autocapitalize="off" /></span>
              <span class="lim {lim}" title={!simple && lim === "lock" ? "--disallowedTools" : ""}>{lim === "lock" ? "🔒" : lim === "warn" ? "⚠" : "✎"} {tt(`tpl.lim.${lim}`)}</span>
            </span>
            <select class="edit" bind:value={r.prof} aria-label={tt("tpl.role")}>
              {#each startProfiles as p, j (p.key)}<option value={j}>{p.label}</option>{/each}
            </select>
          </div>
        {/each}
      </div>
      <div class="brief">
        <b>{tt("tpl.brief", { name: wss[tpl.wi]?.name ?? "" })}</b>
        <span class="m">{tt("tpl.briefSub")}</span>
        <textarea class="edit" bind:value={tpl.brief} rows="5" maxlength="4000" spellcheck="false" placeholder={tt("tpl.briefPh")}></textarea>
        <small class="m">{tt("tpl.briefTest")} <code>Test: npm test</code></small>
      </div>
      <span class="acts">
        <span class="m">{ttn("tpl.foot", tpl.rows.length)}</span>
        <button class="mini" onclick={() => (tpl = null)}>{tt("common.cancel")}</button>
        <button class="mini pri" onclick={runTemplate}>{ttn("tpl.run", tpl.rows.length)}</button>
      </span>
    </div>
  {/if}
  {#if briefDlg}
    <!-- FR-99 P4 (L9): the workspace brief on its own -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div class="confirm tpldlg briefdlg" role="dialog" aria-label={tt("brief.title", { name: wss[briefDlg.wi]?.name ?? "" })} tabindex="-1" onkeydown={(e) => e.key === "Escape" && (briefDlg = null)}>
      <span class="thd"><b>{tt("brief.title", { name: wss[briefDlg.wi]?.name ?? "" })}</b><button class="mini" onclick={() => (briefDlg = null)} aria-label={tt("common.close")}>×</button></span>
      <span class="m">{tt("brief.sub")}</span>
      <div class="brief">
        <!-- svelte-ignore a11y_autofocus -->
        <textarea class="edit" bind:value={briefDlg.text} rows="8" maxlength="4000" spellcheck="false" autofocus placeholder={tt("tpl.briefPh")}></textarea>
        <small class="m">{tt("tpl.briefTest")} <code>Test: npm test</code></small>
      </div>
      <!-- FR-119 pen 108: when the brief takes effect, and its length -->
      <span class="bnote">ⓘ {tt("brief.when")}</span>
      <span class="acts">
        <span class="m bwords">{tt("brief.words", { n: briefDlg.text.trim() ? briefDlg.text.trim().split(/\s+/).length : 0 })}</span>
        <button class="mini" onclick={() => (briefDlg = null)}>{tt("common.cancel")} <span class="keys">Esc</span></button>
        <button class="mini pri" onclick={saveBrief}>{tt("common.save")}</button>
      </span>
    </div>
  {/if}
  {#if handDlg}
    {@const hp = handDlg.pane}
    {@const pick = handTargets.find((x) => x.to === handDlg?.to)}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    {@const sum = handDlg.limit}
    {@const title = tt(sum ? "hand.titleLimit" : "hand.title", { to: pick?.label ?? "…" })}
    <div class="confirm handdlg" role="dialog" aria-label={title} tabindex="-1" onkeydown={(e) => e.key === "Escape" && (handDlg = null)}>
      <span class="thd"><b>{title}</b><button class="mini" onclick={() => (handDlg = null)} aria-label={tt("common.close")}>×</button></span>
      <span class="m">{tt("hand.sub")}</span>
      <div class="hrow">
        <span class="hbox"><span class="aico {paneAgent(hp)}">{GLYPH[paneAgent(hp)] ?? "›"}</span><span class="two"><b>{labels[hp] || meta[hp]?.name}</b><small>{sum ? tt("hand.fromLimit", { agent: agentName(meta[hp]?.profile) }) : agentName(meta[hp]?.profile)}</small></span></span>
        <span aria-hidden="true">→</span>
        <select class="hbox" bind:value={handDlg.to} aria-label={tt("hand.to")}>
          <option value="" disabled>{tt("hand.pick")}</option>
          {#each handTargets as x (x.to)}<option value={x.to}>{x.label} · {x.sub}</option>{/each}
        </select>
      </div>
      {#if sum}
        <!-- TECH 80 / pen 93: the limited agent can't write it, so the user reads and edits what Gembala drafted -->
        <span class="hsumhd"><b>{tt("hand.sum")}</b><small>{tt("hand.sumBy")}</small></span>
        <div class="hsum">
          <label><span>{tt("hand.f.status")}</span>
            <select class="st-{sum.status}" bind:value={sum.status}>
              {#each ["partial", "done", "blocked"] as const as s (s)}<option value={s}>● {tt(`hand.st.${s}`)}</option>{/each}
            </select></label>
          {#each ["goal", "decisions", "files", "remaining", "evidence"] as const as f (f)}
            <label><span>{tt(`hand.f.${f}`)}</span><textarea rows={rowsOf(sum[f])} bind:value={sum[f]} spellcheck="false"></textarea></label>
          {/each}
        </div>
      {:else}
        <span class="m">{tt("hand.how", { name: agentName(meta[hp]?.profile) })}</span>
      {/if}
      {#if handDlg.err}<span class="err">{handDlg.err}</span>{/if}
      <span class="acts">
        {#if sum?.held}<span class="hheld">{ttn("hand.held", sum.held)}</span>{/if}
        <button class="mini" onclick={() => (handDlg = null)}>{tt("common.cancel")}</button>
        <button class="mini pri" disabled={!pick || handDlg.busy} onclick={sendHandoff}>↪ {tt("hand.send", { to: pick?.label ?? "" })}</button>
      </span>
    </div>
  {/if}
  {#if wt}
    <!-- FR-71: worktree dialog (pen screen 07) -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div class="confirm wtdlg" role="dialog" aria-label={tt("wt.title")} tabindex="-1"
      onkeydown={(e) => (e.key === "Escape" ? (wt = null) : e.key === "Enter" && !e.isComposing && (e.preventDefault(), createWorktree()))}>
      <b>{tt("wt.title")}</b>
      <span class="m">{tt("wt.from", { dir: home(wt.root) })}</span>
      <label>{tt("set.prof.name")} <input class="edit" bind:value={wt.name} spellcheck="false" autocapitalize="off"
        oninput={() => wt && !wt.dirSet && (wt.dir = wtDir(wt))} /></label>
      <label>{tt("set.prof.folder")} <span class="wtdir"><input class="edit" bind:value={wt.dir} spellcheck="false" autocapitalize="off" oninput={() => wt && (wt.dirSet = true)} />
        <button class="mini" type="button" title={tt("wt.pickParent")} aria-label={tt("wt.pickParent")} onclick={pickWtParent}><Icon name="folder" size={14} /></button></span></label>
      <label>{tt("wt.branch")} <input class="edit" value={`gembala/${wt.name.trim()}`} disabled /></label>
      <label>{tt("wt.profile")}
        <select class="edit" bind:value={wt.prof}>
          {#each startProfiles as p, i (p.key)}<option value={i}>{p.label}</option>{/each}
        </select>
      </label>
      {#if wt.plan}<WtFiles bind:plan={wt.plan} repo={wt.root.split("/").pop() ?? ""} />{/if}
      <span class="m note">{tt("wt.note")}</span>
      {#if wt.err}<span class="err">{wt.err}</span>{/if}
      <span class="acts">
        <button class="mini" onclick={() => (wt = null)}>{tt("common.cancel")} <span class="keys">Esc</span></button>
        <button class="mini pri" onclick={createWorktree} disabled={!startProfiles.length || wt.busy}>{tt(wt.busy ? "wts.making" : wt.plan ? "wts.go" : "wt.create")} <span class="keys">Enter</span></button>
      </span>
    </div>
  {/if}
  {#if wtDel}
    <div class="confirm wtdlg" role="alertdialog" aria-label={tt("wtdel.aria")}>
      <!-- FR-119 pen 107: question title, one row per lost file, what stays -->
      <b title={home(wtDel.dir)}>{tt("wtdel.title", { dir: wtDel.dir.split("/").pop() ?? "" })}</b>
      <span class="m">{ttn("wtdel.sub", wtDel.files.length)}</span>
      <div class="wfiles">{#each wtDel.files.slice(0, 30) as f (f.path)}<span class="wf"><b class="wst st-{f.st}">{f.st}</b><code>{f.path}</code>{#if f.add}<i class="wadd">+{f.add}</i>{/if}{#if f.del}<i class="wdel">-{f.del}</i>{/if}</span>{/each}{#if wtDel.files.length > 30}<span class="m">{ttn("chg.more", wtDel.files.length - 30)}</span>{/if}</div>
      <span class="wkeep">{@render icon("branch")} {tt("wtdel.keep")}</span>
      <span class="acts">
        <button class="mini" onclick={() => (wtDel = null)}>{tt("common.cancel")}</button>
        <button class="mini danger" onclick={() => ((wtDel = null), wtForce())}>{tt("wtdel.go")}</button>
      </span>
    </div>
  {/if}
  {#if pal}
    <!-- FR-39: command palette (Gembala.pen 03) -->
    <div class="confirm picker palette" role="dialog" aria-label={tt("pal.aria")}>
      <div class="psearch">
        <svg class="pfind" viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="4.4" fill="none" stroke="currentColor" stroke-width="1.4" /><path d="M10.4 10.4 14 14" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" /></svg>
        <!-- svelte-ignore a11y_autofocus -->
        <input class="edit" bind:value={pal.q} autofocus placeholder={tt("side.find")} aria-label={tt("side.find")} spellcheck="false" autocapitalize="off"
          oninput={() => pal && (pal.sel = 0)}
          onkeydown={(e) => {
            const n = palItems.length;
            if (e.key === "ArrowDown" && n) (e.preventDefault(), pal && (pal.sel = (pal.sel + 1) % n));
            if (e.key === "ArrowUp" && n) (e.preventDefault(), pal && (pal.sel = (pal.sel + n - 1) % n));
            if (e.key === "Enter") (e.preventDefault(), palRun(pal?.sel ?? 0));
            if (e.key === "Escape") (e.preventDefault(), (pal = null));
          }} onblur={() => setTimeout(() => (pal = null), 150)} />
        <button class="esc" aria-label={tt("pal.close")} onclick={() => (pal = null)}>Esc</button>
      </div>
      <div class="pallist" role="listbox" aria-label={tt("pal.results")}>
        {#each palRows as row}
          {#if row.kind === "head"}
            <span class="ph" role="presentation">{row.h}</span>
          {:else}
            <button class="opt" class:on={row.i === pal.sel} role="option" aria-selected={row.i === pal.sel} onpointerdown={(e) => e.preventDefault()} onclick={() => palRun(row.i)}>
              <span class="pico">{#if row.it.agent}<span class="aico {row.it.agent}">{GLYPH[row.it.agent] ?? "›"}</span>{:else if row.it.icon}<Icon name={row.it.icon} size={14} />{:else}→{/if}</span>
              <span class="plbl">{row.it.label}</span>
              <span class="keys">{row.it.hint}</span>
            </button>
          {/if}
        {:else}
          <span class="pempty">{tt("pal.none")}</span>
        {/each}
      </div>
      <span class="pfoot">{tt("pal.foot")}</span>
    </div>
  {/if}
  {#if picker}
    <div class="confirm picker" role="listbox" aria-label={tt("pick.aria")}>
      {#each picker.items as p, i (p.key)}
        <button class="opt" class:on={i === picker.sel} role="option" aria-selected={i === picker.sel} onclick={() => pick(i)}>
          <span class="num">{i < 9 ? i + 1 : ""}</span>
          <span>{p.label}</span>
          <span class="keys">{p.missing ? tt("main.notInstalled") : p.command || "$SHELL"}</span>
        </button>
      {/each}
      <span class="keys">{tt("pick.hint")}</span>
    </div>
  {/if}
  {#if zoomed}<span class="zoom">{tt("main.zoomed", { key: combo("pane.zoom.toggle") })}</span>{/if}
  <ContextMenu bind:menu />
  <div class="toast" class:show={!!toast} role="status" aria-live="polite">{toast}</div>
</div>
{#if __GEMBALA_DEBUG__}<span class="devtag" title={__GEMBALA_DEBUG__}>{__GEMBALA_DEBUG__}</span>{/if}
<!-- outside .grid: a fixed .grid is its own stacking layer, so inside it Settings (z-index 10) lost to the sidebar grip (4) and the rail (6) -->
{#if settingsOpen && cfg}
  <Settings {cfg} {meta} {tg} {upd} {aiOpen} drafts={aiDrafts} onai={startAi} onbuilder={(id: string, tpl = "") => ((settingsOpen = false), openRecipeTab(id, tpl))} ondraft={(d: string) => (aiDrafts = aiDrafts.filter((x) => x.draft !== d))}
    onpane={(p: number) => ((settingsOpen = false), meta[p] && !dead[p] && jumpTo(p))} start={settingsSec} workspaces={wss.map((w) => ({ id: w.id, name: w.name, accounts: w.accounts }))} onclose={() => ((settingsOpen = false), (settingsSec = "umum"), (aiOpen = null))} onquitall={askQuitAll} onlogin={loginAccount} onreport={() => ((settingsOpen = false), (reportDraft = { title: "", body: "" }))}
    oninstall={(a: Pick<Agent, "name" | "install">) => ((settingsOpen = false), installInTerminal(a))} onguide={(agent: string) => (GUIDE[agent] ? () => (linkAsk = GUIDE[agent]) : undefined)}
    onresetHints={() => { helperTip = true; hintReset += 1; try { localStorage.removeItem(TIP_KEY); } catch {} }} onwhatsnew={() => (settingsOpen = false, openWhatsNew())}
    hosts={hosts.map((h) => ({ name: h.name, bin: h.bin ?? "", state: hostShown(h.name), label: h.label }))} {hostsStart} onHostsStart={(on: boolean) => (hostsStart = on)} onHostOff={setHostOff} onHostRename={renameHost} onAddHost={() => ((settingsOpen = false), (hostAsk = true))}
    {consoles} {tgHosts} {appVer} {hostUpd} onHostUpdate={(n: string) => (hostUpdAsk = n)} onHostAgent={installOnHost} onHostLogin={(n: string) => ((settingsOpen = false), hostTerminal(`ssh ${n} true`))} onHostWaitEnd={(n: string) => delete hostUpd[n]} onRemoveHost={removeHost} onReconnect={(n: string) => { const h = hosts.find((x) => x.name === n); if (h) void connectHost(h); }} />
{/if}
{#if hostAsk}
  <HostDialog {appVer} known={hosts.map((h) => h.name)} onTerminal={hostTerminal} onClose={() => (hostAsk = false)}
    onAdded={(h: { name: string; bin: string; label: string }) => ((hostAsk = false), addHost(h.name, h.bin.startsWith("/") ? h.bin : undefined, h.label))} />
{/if}
{#if hostUpdAsk}
  <HostUpdate host={labelOf(hostUpdAsk)} from={hostVer[hostUpdAsk] ?? "?"} to={appVer} panes={hostPanes(hostUpdAsk)} sleeps={!!consoles[hostUpdAsk]}
    onClose={() => (hostUpdAsk = "")} onGo={(wait) => { const n = hostUpdAsk; hostUpdAsk = ""; void updateHost(n, wait).then(() => { const u = hostUpd[n]; if (u?.err) say(u.err); }); }} />
{/if}
{#if hostDel}
  <div class="confirm ask over" role="alertdialog" aria-label={tt("hostm.delTitle", { host: labelOf(hostDel) })}>
    <b class="ctitle">{tt("hostm.delTitle", { host: labelOf(hostDel) })}</b>
    <span>{tt("hostm.delBody", { host: labelOf(hostDel) })}</span>
    <span class="acts">
      <button class="mini" onclick={() => (hostDel = "")}>{tt("common.cancel")}</button>
      <button class="mini danger" onclick={() => { const n = hostDel; hostDel = ""; void removeHost(n); }}>{tt("common.delete")}</button>
    </span>
  </div>
{/if}

<!-- 3b: builder tabs stay mounted (their edits survive a switch to a pane tab) and are only shown while current -->
{#each rtabs as r (r.key)}
  <div class="rpane" hidden={showKey !== r.key} style:left="{left}px" style:top={sidebar ? "0" : "28px"} style:right="{rightPad}px">
    <RecipeBuilder id={r.rid} tpl={r.tpl} names={agentNames} {simple} profiles={stepProfiles} active={showKey === r.key} onformulate={(profile, need, model, effort) => formulateStep(r.key, profile, need, model, effort)} onopenpane={jumpTo} onduplicate={(rid) => openRecipeTab(rid)} bind:this={rrefs[r.key]}
      onstate={(x) => (rtabs = patchRecipe(rtabs, r.key, x))} onclose={() => dropRecipe(r.key)} />
  </div>
{/each}

{#if ramAsk}
  <!-- FR-125: one more agent than the host carries comfortably: the user decides -->
  <div class="confirm ask over" role="alertdialog" aria-label={tt("host.ramTitle", { host: labelOf(ramAsk.host) })}>
    <b class="ctitle">{tt("host.ramTitle", { host: labelOf(ramAsk.host) })}</b>
    <span>{tt("host.ramBody", { host: labelOf(ramAsk.host) })}</span>
    <span class="acts">
      <button class="mini" onclick={() => ramAsk?.go(false)}>{tt("common.cancel")}</button>
      <button class="mini danger" onclick={() => ramAsk?.go(true)}>{tt("host.ramGo")}</button>
    </span>
  </div>
{/if}
{#if hostNewerAsk}
  {@const hn = hostNewerAsk}
  {@const there = Object.keys(meta).map(Number).filter((p) => hostOf(p)?.name === hn && AGENTS.includes(meta[p]?.agent)).length}
  <!-- TECH 79.4 / pen 243: the machine is newer than this app; the app is what gets the update -->
  <div class="confirm ask over quitdlg" role="alertdialog" aria-label={tt("hostnew.title")} tabindex="-1" onkeydown={(e) => e.key === "Escape" && (hostNewerAsk = null)}>
    <span class="thd"><b>{tt("hostnew.title")}</b><button class="mini" onclick={() => (hostNewerAsk = null)} aria-label={tt("common.close")}>×</button></span>
    <span class="m">{tt("hostnew.sub", { host: labelOf(hn) })}</span>
    <div class="qrows">
      <div class="qrow"><Icon name="laptop" size={14} /><span class="two"><b>{tt("host.thisMac")}</b><small>Gembala {appVer}</small></span><small class="stay warn">{tt("host.outdated")}</small></div>
      <div class="qrow"><Icon name="server" size={14} /><span class="two"><b>{labelOf(hn)}</b><small>Gembala {hostVer[hn] || "?"}{there ? `. ${ttn("hostnew.there", there)}` : ""}</small></span><small class="stay ok">{tt("host.newerOk")}</small></div>
    </div>
    <span class="m">ⓘ {tt("hostnew.note", { host: labelOf(hn) })}</span>
    <span class="acts">
      <button class="mini" onclick={() => (hostNewerAsk = null)}>{tt("hostnew.later")}</button>
      <button class="mini pri" onclick={updateForHost}>{hostVer[hn] ? tt("hostnew.go", { ver: hostVer[hn] }) : tt("hostnew.goAny")}</button>
    </span>
  </div>
{/if}
{#if quitDlg}
  {@const q = quitDlg}
  {@const stop = q.rows.filter((r) => !r.lost && q.checked[r.key]).reduce((n, r) => n + r.agents, 0)}
  <!-- also opened from Settings > General (z-index 10): sits above it (9 Nov: covered, Esc first to see it) -->
  <!-- TECH 79.1 / pen 241: one row per machine; what isn't checked keeps running after the app closes -->
  <div class="confirm ask over quitdlg" role="alertdialog" aria-label={tt("quit.aria")}>
    <span class="thd"><b>{tt("quit.title")}</b><button class="mini" onclick={() => (quitDlg = null)} aria-label={tt("common.close")}>×</button></span>
    <span class="m">{tt("quit.sub")}</span>
    <div class="qrows">
      {#each q.rows as r (r.key)}
        <label class="qrow" class:lost={r.lost}>
          {#if r.lost}<Icon name="cut" size={14} />{:else}<input type="checkbox" bind:checked={q.checked[r.key]} disabled={q.busy} />{/if}
          <span class="two"><b>{r.label}</b><small>{r.lost ? tt("quit.lost") : `${ttn("quit.agents", r.agents)}${r.working ? `, ${ttn("quit.working", r.working)}` : ""}.${r.key !== QUIT_LOCAL && r.panes.length ? ` ${tt("quit.hostStays")}` : ""}`}</small></span>
          {#if r.lost}<small class="stay">{tt("quit.stays")}</small>{/if}
        </label>
      {/each}
    </div>
    {#if q.err}<span class="err">{q.err}</span>{/if}
    <span class="acts">
      <label class="qrem"><input type="checkbox" bind:checked={q.remember} /> {tt("quit.remember")}</label>
      <button class="mini" onclick={() => (quitDlg = null)}>{tt("common.cancel")} <span class="keys">Esc</span></button>
      <button class="mini danger" disabled={q.busy} onclick={quitAll}>{stop ? ttn("quit.go", stop) : tt("quit.goNone")} <span class="keys">Enter</span></button>
    </span>
  </div>
{/if}
{#if whatsNew && whatsNew.length && !whatsNewBlocked}
  <!-- FR-103 (mockup 1): the window recedes and a click here is Oke (same as Esc); the card sits above it, so a click inside does nothing -->
  <div class="wnveil" role="presentation" aria-hidden="true" onclick={dismissWhatsNew}></div>
  <div class="confirm whatsnew" role="dialog" aria-label={tt("set.diag.whatsNew")}>
    <span class="wnhead">
      <b class="ctitle">{tt("whatsnew.title", { version: whatsNew[0]?.version ?? appVer })}</b>
      {#if whatsNewAuto && whatsNew.length > 1}<span class="wnskip">{ttn("whatsnew.skipped", whatsNew.length - 1)}</span>{/if}
    </span>
    <div class="wnbody">
      {#each whatsNew as release (release.version)}
        {#if release !== whatsNew[0]}<h3>{release.version}</h3>{/if}
        <ul>{#each release.bullets as bullet (bullet)}<li>{#each inline(bullet) as part}<span class:bold={part.kind === "bold"} class:code={part.kind === "code"}>{part.text}</span>{/each}</li>{/each}</ul>
      {/each}
    </div>
    <span class="acts"><button class="mini pri" onclick={dismissWhatsNew}>{tt("common.ok")}</button></span>
  </div>
{/if}

<style>
  .md-picker-backdrop{position:fixed;inset:0;z-index:20;display:grid;place-items:center;background:#0008}.md-picker-dialog{width:min(480px,90vw)}.md-picker{display:grid;gap:14px;padding:20px;background:var(--bg);color:var(--fg);border:1px solid var(--line);border-radius:10px;box-shadow:0 8px 32px #0005}.md-picker input{padding:10px;background:var(--bg);color:var(--fg);border:1px solid var(--line);border-radius:6px}.md-picker div{display:flex;justify-content:flex-end;gap:8px}
  /* FR-34: fallback icon font (Nerd Fonts v3.4.0, MIT); loaded only when there are PUA glyphs missing from the main font */
  @font-face {
    font-family: "Symbols Nerd Font Mono";
    src: url("/fonts/SymbolsNerdFontMono-Regular.woff2") format("woff2");
    font-display: block;
  }
  /* Hack = Warp's default font (MIT + Bitstream Vera, static/fonts/Hack-LICENSE.md) */
  @font-face {
    font-family: "Hack";
    src: url("/fonts/hack-regular.woff2") format("woff2");
    font-display: block;
  }
  @font-face {
    font-family: "Hack";
    src: url("/fonts/hack-bold.woff2") format("woff2");
    font-weight: bold;
    font-display: block;
  }
  @font-face {
    font-family: "Hack";
    src: url("/fonts/hack-italic.woff2") format("woff2");
    font-style: italic;
    font-display: block;
  }
  @font-face {
    font-family: "Hack";
    src: url("/fonts/hack-bolditalic.woff2") format("woff2");
    font-weight: bold;
    font-style: italic;
    font-display: block;
  }
  /* keyboard focus always visible; inputs with their own marker (classed outline: none) aren't affected */
  :global(:focus-visible) {
    outline: 1px solid var(--accent);
    outline-offset: 1px;
  }
  /* press feedback: any button dims briefly when clicked (TECH 19 Responsive) */
  :global(button:active:not(:disabled)) {
    opacity: 0.7;
  }
  :global(:root) {
    --bg: #000000;
    --fg: #e5e5e5;
    --muted: #8b8b8b;
    --line: #262626;
    --card: #111111;
    --side: #111111;
    --dim: rgba(0, 0, 0, 0.25); /* dim text of an unfocused pane stays readable; the blue line on the pane head already marks focus */
    /* FR-117: one meaning, one shade, in every panel. Components use these without a fallback; theme.test.ts checks
       that both themes define the same tokens and that text tokens reach 4.5:1 on --bg, --side and --card */
    --tx-red: #f87171;
    --tx-green: #4ade80;
    --tx-amber: #fbbf24;
    --tx-blue: #60a5fa;
    --tx-purple: #c084fc;
    --tx-codex: #34d399;
    --tx-claude: #e8835f;
    --tx-commandcode: #ca8a04;
    --tx-gemini: #4285f4;
    --tx-agy: #a78bfa;
    --dot-amber: #fbbf24; /* dots and fills that mean "needs you": 3:1 is enough there, so light keeps them orange, not brown */
    --dot-idle: #6e6e6e;
    /* FR-119: the sidebar's own surfaces: agent boxes and search, the tab on screen, thin lines, the "needs you" box */
    --field: #1d1d1d;
    --on: #242424;
    --rail: #2c2c2c;
    --need-bg: #2a2313;
    --need-btn: #fbbf24;
    --need-fg: #1a1204;
    --accent: #3b82f6; /* borders, switches, selection; text uses --tx-blue */
    --pri-bg: #1e3a8a;
    --pri-line: #1d4ed8;
    --pri-fg: #dbeafe;
    --diff-add-bg: #165b35;
    --diff-del-bg: #782c36;
    /* FR-119 Saran: a secondary button is one step up from the card it sits on (pen 71: #242424 on #111, edge #2c2c2c);
       inside a pane (timeline chips, cards) it is a borderless --field fill */
    --btn: color-mix(in srgb, var(--fg) 9%, var(--card));
    --btn-line: color-mix(in srgb, var(--fg) 13%, var(--card));
  }
  /* FR-119 item 6: warm gray light theme (pen T48R, T54, T56), dimmed on purpose so it doesn't glare; sidebar darker than
     the panes. One block only: "system" is resolved to data-theme in the script, so there is no media-query copy to drift */
  :global(:root[data-theme="light"]) {
    --bg: #e6e4e1;
    --fg: #38373b;
    --muted: #535055;
    --line: #c8c5c0;
    --card: #f4f2f0;
    --side: #dad8d4;
    --dim: rgba(230, 228, 225, 0.25);
    --tx-red: #98232d;
    --tx-green: #205a2b;
    --tx-amber: #694700;
    --tx-blue: #1d5290;
    --tx-purple: #593d9b;
    --tx-codex: #0b5543;
    --tx-claude: #7c3c1f;
    --tx-commandcode: #694c00;
    --tx-gemini: #1d4f9e;
    --tx-agy: #54399b;
    --dot-amber: #a85a08;
    --dot-idle: #76737a;
    --field: #e6e4e1;
    --on: #f4f2f0;
    --rail: #c0bdb7;
    --need-bg: #f0e1bf;
    --need-btn: #e8b23e;
    --need-fg: #1a1204;
    --accent: #2f6db8;
    --pri-bg: #1d5290;
    --pri-line: #1d5290;
    --pri-fg: #ffffff;
    --diff-add-bg: #cfe0cc;
    --diff-del-bg: #ecd0cc;
    --btn: color-mix(in srgb, var(--fg) 9%, var(--card));
    --btn-line: color-mix(in srgb, var(--fg) 13%, var(--card));
  }
  :global(html, body) {
    margin: 0;
    height: 100%;
    background: var(--bg);
    color: var(--fg);
    font-family: system-ui, -apple-system, sans-serif; /* a screen that sets none would show in Times */
    overflow: hidden;
  }
  .grid {
    position: fixed;
    inset: 0;
  }
  .rpane {
    position: fixed;
    bottom: 0;
    z-index: 4;
  }
  .rpane[hidden] {
    display: none;
  }
  .empty {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: var(--muted);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .drag {
    position: absolute;
    inset: 0 0 auto 0;
    height: 36px;
  }
  .drag.top {
    position: fixed;
    height: 28px;
    z-index: 5;
  }
  /* polish ala Warp: huruf halus, scrollbar tipis, hover lembut */
  :global(body) {
    -webkit-font-smoothing: antialiased;
  }
  /* terminal: font weight like Warp; antialiased makes text dim/thin on dark screens */
  :global(.xterm) {
    -webkit-font-smoothing: auto;
  }
  :global(::-webkit-scrollbar) {
    width: 8px;
    height: 8px;
  }
  :global(::-webkit-scrollbar-track) {
    background: transparent;
  }
  :global(::-webkit-scrollbar-thumb) {
    border: 2px solid transparent;
    border-radius: 4px;
    background: var(--line) padding-box;
  }
  :global(::-webkit-scrollbar-thumb:hover) {
    background: var(--muted) padding-box;
  }
  .opt,
  .chip,
  .hb {
    transition: background-color 120ms, color 120ms;
  }
  @media (prefers-reduced-motion: reduce) {
    .opt,
    .chip,
    .hb {
      transition: none;
    }
  }
  .edit {
    width: 100%;
    box-sizing: border-box;
    padding: 5px 8px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    outline: none;
  }
  /* FR-37 pane drag: blue drop zone with the target label, a copy of the pane name follows the cursor */
  .dropzone {
    position: fixed;
    z-index: 40;
    box-sizing: border-box;
    display: grid;
    place-items: center;
    border: 2px solid var(--accent);
    border-radius: 6px;
    background: color-mix(in srgb, var(--accent) 22%, transparent);
    pointer-events: none;
  }
  .dropzone span {
    padding: 3px 8px;
    border-radius: 4px;
    background: var(--accent);
    color: #fff;
    font: 12px system-ui, -apple-system, sans-serif;
  }
  :global(.dragghost.panedrag) {
    width: auto;
    padding: 3px 8px;
    font-size: 12px;
  }
  :global(.dragghost) {
    position: fixed;
    z-index: 50;
    box-sizing: border-box;
    border: 1px solid var(--accent);
    border-radius: 6px;
    background: var(--side);
    box-shadow: 0 6px 16px rgb(0 0 0 / 0.35);
    font: 13px system-ui, -apple-system, sans-serif;
    color: var(--fg);
    pointer-events: none;
    overflow: hidden;
  }
  :global(.dragghost > *) {
    margin: 0 !important;
    padding: 0 !important;
  }
  :global(.dragghost > * > *) {
    margin-top: 0 !important;
  }
  .helper-head {
    position: absolute;
    height: 32px;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 8px;
    border-bottom: 1px solid var(--line);
    background: var(--bg);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .gstrip {
    gap: 6px;
  }
  /* Warp-style tabs: no outline, the active chip is a soft fill (the focused tile already has the blue ring) */
  .gchip,
  .gadd {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 22px;
    padding: 0 8px;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
    white-space: nowrap;
  }
  .gchip {
    max-width: 180px;
  }
  .gchip:hover,
  .gadd:hover {
    background: color-mix(in srgb, var(--fg) 6%, transparent);
    color: var(--fg);
  }
  .gchip.on {
    background: color-mix(in srgb, var(--fg) 11%, transparent);
    color: var(--fg);
  }
  .gchip.blocked {
    color: var(--tx-amber);
  }
  /* × only where it can be meant: the hovered or open chip */
  .gchip .gx {
    visibility: hidden;
  }
  .gchip:hover .gx,
  .gchip.on .gx,
  .gchip:focus-visible .gx {
    visibility: visible;
  }
  .gchip {
    position: relative;
    user-select: none;
  }
  .gchip.dropl::before,
  .gchip.dropr::before {
    content: "";
    position: absolute;
    top: -2px;
    bottom: -2px;
    width: 3px;
    border-radius: 2px;
    background: var(--accent);
  }
  .gchip.dropl::before {
    left: -5px;
  }
  .gchip.dropr::before {
    right: -5px;
  }
  .nchip { flex: 0 1 auto; min-width: 48px; }
  .nchip i { flex: none; width: 7px; height: 7px; border-radius: 50%; background: var(--muted); }
  .nchip i.working { background: var(--tx-blue); }
  .nchip i.blocked { background: var(--dot-amber); }
  .nchip i.done { background: var(--tx-green); }
  .nchip:focus-visible { outline: 2px solid var(--accent); outline-offset: -1px; }
  .nhint { min-width: 0; overflow: hidden; color: var(--muted); font-size: 11px; text-overflow: ellipsis; white-space: nowrap; }
  .gname {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .gtag {
    font-size: 10px;
    color: var(--muted);
    opacity: 0.7;
  }
  .gwaitl {
    font-size: 11px;
    color: var(--tx-amber);
    font-weight: 600;
  }
  .helper-head > .gcount {
    flex: none;
    font-size: 12px;
    color: var(--muted);
  }
  .gx {
    border: 0;
    padding: 0 2px;
    background: transparent;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
  }
  .gx:hover {
    color: var(--fg);
  }
  .tile.gfocus {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .tile.gwait::after {
    content: "";
    position: absolute;
    inset: 0 0 auto;
    height: 2px;
    background: var(--dot-amber);
    z-index: 3;
    pointer-events: none;
  }
  .jbtn {
    width: auto;
    padding: 0 8px;
  }
  .jback {
    position: fixed;
    inset: 0;
    z-index: 29;
  }
  .jejerin {
    position: fixed;
    z-index: 30;
    display: grid;
    gap: 6px;
    /* openJejerin keeps it 288px from the right edge: 280 wide in all, padding and border included */
    box-sizing: border-box;
    width: 280px;
    padding: 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--side);
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.35);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .jrow {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .jrow.off {
    opacity: 0.45;
  }
  .jname {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .jprev {
    position: relative;
    height: 80px;
    border: 1px solid var(--line);
    border-radius: 4px;
  }
  .jprev i {
    position: absolute;
    box-sizing: border-box;
    display: grid;
    place-items: center;
    border: 1px solid var(--accent);
    font: 11px system-ui, sans-serif;
    font-style: normal;
    color: var(--muted);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }
  .jacts {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
  .dragsrc {
    position: fixed;
    z-index: 39;
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--bg) 55%, transparent);
    pointer-events: none;
  }
  .dragsrc span,
  .draghint span {
    padding: 4px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--card);
    color: var(--muted);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .draghint {
    position: fixed;
    z-index: 41;
    display: flex;
    justify-content: center;
    pointer-events: none;
  }
  .dropzone.bad {
    border-color: var(--tx-red);
    background: color-mix(in srgb, var(--tx-red) 22%, transparent);
  }
  .dropzone.bad span {
    background: var(--tx-red);
    color: var(--bg);
  }
  .helper-head > span {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* FR-76: the bell panel stands beside the rail while the sidebar is folded */
  .notes.narrow {
    left: 56px;
    bottom: 12px;
    max-width: calc(100vw - 64px);
  }
  .notes {
    position: fixed;
    left: 8px;
    bottom: 46px;
    z-index: 7;
    display: flex;
    flex-direction: column;
    width: 380px;
    max-width: calc(100vw - 16px);
    max-height: min(560px, calc(100vh - 80px));
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
  }
  .nhead {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    padding: 10px 12px;
    border-bottom: 1px solid var(--line);
  }
  .nlink {
    padding: 0;
    border: 0;
    background: none;
    color: var(--tx-blue);
    font: inherit;
    font-size: 12px;
  }
  .nlink:hover {
    text-decoration: underline;
  }
  .nlist {
    overflow-y: auto;
  }
  .nrow {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    width: 100%;
    padding: 10px 12px;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
  }
  .nrow:hover {
    background: color-mix(in srgb, var(--line) 55%, transparent);
  }
  .nrow .dot {
    flex: none;
    margin: 5px 0 0;
  }
  /* FR-76: unseen = bold title, the dot only tells the kind */
  .nrow.seen .ntitle {
    font-weight: 400;
  }
  .notes .nwhere {
    padding: 10px 12px 0;
    font-weight: 600;
  }
  /* folded history, indented under the title (row padding + dot + gap) */
  .nmore,
  .nold {
    display: flex;
    justify-content: space-between;
    box-sizing: border-box;
    width: 100%;
    padding: 0 12px 8px 25px;
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 12px;
    text-align: left;
  }
  .nmore {
    margin-top: -6px;
  }
  .nmore:hover {
    color: var(--fg);
  }
  /* FR-76: a permission that is no longer waiting fades into history */
  .nrow.past {
    opacity: 0.55;
  }
  .nmain {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }
  .ntitle {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
  }
  .nwhat {
    color: var(--muted);
  }
  .nwhere,
  .nrow .k,
  .nfoot,
  .nempty {
    color: var(--muted);
    font-size: 11px;
  }
  .nempty {
    padding: 14px 12px;
  }
  .nfoot {
    padding: 8px 12px;
    border-top: 1px solid var(--line);
  }
  /* FR-114 mockup 45: card over a host pane whose ssh is down */
  .hostcut {
    position: absolute;
    left: 50%;
    top: 30%;
    transform: translateX(-50%);
    z-index: 5;
    width: min(380px, 90%);
    box-sizing: border-box;
    padding: 14px 16px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--bg);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
  }
  .hostcut p {
    margin: 8px 0;
    color: var(--muted);
    line-height: 1.45;
  }
  .hostcut code {
    display: block;
    font-family: "SF Mono", Menlo, monospace;
    white-space: pre-wrap;
    font-size: 11px;
    color: var(--muted);
  }
  .hostcut button {
    display: block;
    margin: 10px 0 0 auto;
    padding: 5px 12px;
    border: 1px solid var(--accent);
    border-radius: 5px;
    background: none;
    color: var(--fg);
    font: inherit;
    cursor: pointer;
  }
  /* FR-59: pemilih folder */
  .dirs .dqw {
    position: relative;
    display: flex;
  }
  .dirs .dqw input {
    flex: 1;
  }
  .dirs .dqw small {
    position: absolute;
    top: 50%;
    right: 10px;
    color: var(--muted);
    transform: translateY(-50%);
    pointer-events: none;
  }
  .dirs .opt.up,
  .dirs .opt.finder {
    border-top: 1px solid var(--line);
  }
  .dirs .opt.finder {
    color: var(--muted);
  }
  .dirs .dq {
    margin: 2px 2px 4px;
    padding: 6px 8px;
    border: 1px solid var(--line);
    border-radius: 5px;
    background: var(--bg);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
    outline: none;
  }
  .dirs .dq:focus {
    border-color: var(--accent);
  }
  .dirs .opt {
    align-items: center;
  }
  .tt {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    margin: 0 7px 1px 0;
    border-radius: 50%;
    background: var(--line);
  }
  .dot.blocked,
  .dot.permission,
  .dot.answer,
  .dot.password {
    background: var(--dot-amber);
  }
  /* FR-87 bell kinds: waiting for your OK, failed / hit a limit */
  .dot.approve {
    background: var(--tx-purple);
  }
  .dot.failed,
  .dot.limit {
    background: var(--tx-red);
  }
  .dot.done {
    background: var(--tx-green);
  }
  .dot.working {
    background: var(--tx-blue);
    animation: pulse 1.4s ease-in-out infinite; /* FR-52: working = pulsing */
  }
  .dot.idle {
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--muted);
  }
  @keyframes pulse {
    50% {
      opacity: 0.3;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dot.working {
      animation: none;
    }
  }
  /* FR-52: agent mark in tabs and toolbar */
  .aico {
    display: inline-block;
    width: 1.1em;
    margin-right: 3px;
    font-weight: 700;
    text-align: center;
  }
  .aico.claude {
    color: var(--tx-claude);
  }
  .aico.omp {
    color: var(--tx-purple);
  }
  .aico.codex {
    color: var(--tx-codex);
  }
  .aico.opencode {
    color: var(--tx-blue);
  }
  .aico.commandcode {
    color: var(--tx-commandcode);
  }
  .aico.gemini {
    color: var(--tx-gemini);
  }
.aico.agy { color: var(--tx-agy); }
  .st.blocked {
    color: var(--tx-amber);
    font-weight: 600;
  }
  .st.approve {
    color: var(--tx-purple);
    font-weight: 600;
  }
  .st.done {
    color: var(--tx-green);
  }
  .st.working {
    color: var(--tx-blue);
  }
  .n {
    color: var(--muted);
    font-size: 11px;
  }
  .sub {
    grid-column: 1 / -1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    font-size: 11px;
  }
  .body {
    position: absolute;
    inset: 0;
  }
  /* FR-99 P2: with the permission bar the terminal shrinks instead of sitting under the bar; the bar wraps, so the
     terminal must not be measured before the bar's height is known (flex does that by itself) */
  .body.withpbar {
    display: flex;
    flex-direction: column;
  }
  .tslot.withpbar {
    flex: 1;
    min-height: 0;
    position: relative;
  }
  .pbar {
    flex: none;
    padding: 8px 12px 9px;
    border-bottom: 1px solid rgba(217, 119, 6, 0.45);
    background: rgba(217, 119, 6, 0.08);
    font: 12.5px system-ui, -apple-system, sans-serif;
  }
  .pbar.answer {
    border-bottom-color: rgba(249, 115, 22, 0.45);
    background: rgba(249, 115, 22, 0.08);
  }
  .pbar .pq {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: baseline;
  }
  .pbar .qtext {
    font-size: 13px;
  }
  .pbar .cmd {
    padding: 2px 7px;
    border: 1px solid var(--line);
    border-radius: 5px;
    background: var(--bg);
    font: 12px "SF Mono", Menlo, monospace;
  }
  .pbar .why {
    display: block;
    margin-top: 3px;
    color: var(--muted);
    font-size: 11.5px;
  }
  .pbar .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
    margin-top: 7px;
  }
  .pbar .acts small {
    margin-left: auto;
    color: var(--muted);
    font-size: 11px;
  }
  .pbar .optlist {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-top: 6px;
  }
  .pbar .opt {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 4px 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--card);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
    text-align: left;
    cursor: pointer;
  }
  .pbar .opt:hover {
    border-color: var(--tx-amber);
  }
  .pbar .opt .num {
    min-width: 12px;
    color: var(--muted);
    font: 11px "SF Mono", Menlo, monospace;
  }
  .pbar .reply {
    display: flex;
    gap: 6px;
    margin-top: 7px;
  }
  .pbar .rin {
    flex: 1;
    height: 28px;
    padding: 4px 9px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .pbar .berr {
    margin-top: 6px;
    color: var(--tx-red);
    font-size: 11.5px;
  }
  .hb.msgbox {
    width: auto;
    padding: 0 6px;
    font-size: 11px;
  }
  .hb.msgbox .n {
    color: var(--tx-amber);
    font-weight: 600;
  }
  .body.withbar {
    bottom: 26px;
  }
  .body.withhead {
    top: var(--head-h);
  }
  /* FR-59: input editor docked at the bottom of the pane; extra lines grow upward over the terminal */
  .body.withedit {
    bottom: 86px;
  }
  .body.withedit.withbar {
    bottom: 112px;
  }
  /* FR-59: a clear input box (not plain text that looks like output) */
  .ebox {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 6px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--card);
    transition: border-color 120ms;
  }
  .ebox:focus-within {
    border-color: rgba(59, 130, 246, 0.7);
  }
  .ebox .ps {
    color: var(--tx-blue);
    font: 13px/1.5 "SF Mono", Menlo, monospace;
  }
  .ebox .ghostwrap {
    flex: 1;
    min-width: 0;
  }
  /* narrow pane: the hint gives way first (hidden), then the folder gets cut; the branch stays whole (TECH 19 #9) */
  .ehint {
    flex: 0 1000 auto;
    min-width: 0;
    margin-left: auto;
    overflow: hidden;
    color: var(--muted);
    font-size: 10.5px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* the key hint only in the focused pane; still takes space so the chip row doesn't shift */
  .ehint.off {
    visibility: hidden;
  }
  .editor {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 3;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 12px 10px 14px;
    border-top: 1px solid var(--line);
    background: var(--bg);
  }
  .editor.withbar {
    bottom: 26px;
  }
  .ctx {
    container-type: inline-size;
    display: flex;
    gap: 6px;
    font: 11px system-ui, -apple-system, sans-serif;
  }
  @container (max-width: 600px) {
    .ehint {
      display: none;
    }
  }
  .cchip {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 5px;
    padding: 2px 7px;
    border: 1px solid var(--line);
    border-radius: 4px;
    overflow: hidden;
    color: var(--fg);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .cchip.dir {
    flex: 0 1 auto;
    min-width: 0;
  }
  button.cchip {
    background: none;
    font: inherit;
    cursor: pointer;
  }
  button.cchip:hover {
    background: var(--line);
  }
  .cchip svg {
    flex: none;
    width: 12px;
    height: 12px;
  }
  .ghostwrap {
    position: relative;
  }
  .editor textarea,
  .ghost {
    box-sizing: border-box;
    width: 100%;
    margin: 0;
    padding: 0;
    border: 0;
    font: 13px/1.5 "SF Mono", Menlo, monospace;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .editor textarea {
    position: relative;
    display: block;
    background: transparent;
    color: var(--fg);
    resize: none;
    outline: none;
  }
  /* gray suggestion behind the text: the typed part transparent, the rest faint */
  .ghost {
    position: absolute;
    inset: 0;
    color: var(--muted);
    opacity: 0.6;
    pointer-events: none;
  }
  .ghost .typed {
    color: transparent;
  }
  /* Tab list: above the editor box */
  /* FR-59: Start panel in the middle of a new shell pane; clicks outside the buttons go through to the terminal */
  .start {
    position: absolute;
    inset: 0 0 86px 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    font: 13px system-ui, -apple-system, sans-serif;
    pointer-events: none;
  }
  .start.withhead {
    top: var(--head-h);
  }
  /* pen 01: label + agent row + action row, left-aligned in the card's column */
  .scol {
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: min(520px, 90%);
  }
  .starts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    pointer-events: auto;
  }
  .sbtn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 10px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--card);
    color: var(--fg);
    font: inherit;
    cursor: pointer;
  }
  .sbtn:hover {
    border-color: var(--muted);
  }
  /* a debug/dev build says so in the window strip (top centre, above everything, never in the way of a click) */
  .devtag {
    position: fixed;
    top: 6px;
    left: 50%;
    transform: translateX(-50%);
    z-index: 70;
    padding: 1px 8px;
    border-radius: 999px;
    background: var(--tx-amber);
    color: var(--bg);
    font: 600 11px system-ui, -apple-system, sans-serif;
    pointer-events: none;
  }
  .toast {
    position: absolute;
    left: 50%;
    bottom: 96px;
    z-index: 9;
    padding: 6px 14px;
    border: 1px solid var(--line);
    border-radius: 999px;
    background: var(--card);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.25);
    opacity: 0;
    transform: translate(-50%, 6px);
    transition: opacity 150ms, transform 150ms;
    pointer-events: none;
  }
  .toast.show {
    opacity: 1;
    transform: translate(-50%, 0);
  }
  @media (prefers-reduced-motion: reduce) {
    .toast {
      transition: none;
    }
  }
  /* above the editor box (folder/branch row), not covering the typed text; `.mention` (bottom: 8px) loses */
  .mention.complist {
    left: 10px;
    bottom: calc(100% + 6px);
    min-width: 320px;
    max-height: 260px;
    overflow-y: auto;
  }
  .complist .opt {
    grid-template-columns: 14px 1fr auto;
    font-family: "SF Mono", Menlo, monospace;
  }
  .complist .ico {
    color: var(--muted);
  }
  /* FR-61 variant C: account suggestions like mockup-pilih-akun (system font, two lines, orange icon) */
  .complist.acct {
    min-width: 300px;
    padding: 4px;
    border-radius: 8px;
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.5);
  }
  .complist.acct .opt {
    grid-template-columns: 14px 1fr auto;
    gap: 8px;
    align-items: start;
    padding: 6px 8px;
    border-radius: 5px;
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .complist.acct .ico.claude {
    color: var(--tx-claude);
    font-weight: 700;
  }
  .complist.acct .two {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .complist.acct small {
    overflow: hidden;
    color: var(--muted);
    font-size: 11px;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  /* FR-37: pane head; buttons show when the cursor is over the pane */
  .head {
    position: absolute;
    inset: 0 0 auto 0;
    height: var(--head-h);
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 6px 0 10px;
    border-bottom: 1px solid var(--line);
    color: var(--muted);
    font: 11px system-ui, -apple-system, sans-serif;
    white-space: nowrap;
  }
  /* focused pane in a split tab: thin blue bottom line */
  .head.on {
    border-bottom-color: rgba(59, 130, 246, 0.6);
  }
  .hname {
    display: flex;
    flex: none;
    flex-direction: column;
    min-width: 0;
    max-width: 50%; /* a long note beside it (held by a recipe, ssh) never pushes the name out */
    color: var(--fg);
    line-height: 1.3;
  }
  .hname b {
    overflow: hidden;
    font-size: 12px;
    font-weight: 600;
    text-overflow: ellipsis;
  }
  .hname small {
    overflow: hidden;
    color: var(--muted);
    font-size: 11px;
    text-overflow: ellipsis;
  }
  /* FR-129 (5): one line; what doesn't fit is an icon, never cut text */
  .slim .hname b {
    font-size: 11px;
  }
  .slim :is(.hcwd, .hadd, .hsaver, .ht) {
    display: none;
  }
  .hcwd {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .hadd {
    flex: none;
    color: var(--muted);
  }
  /* a note in the head shrinks (full text in its title); the buttons after it always stay */
  .portchip {
    display: flex;
    flex: none;
    align-items: center;
    gap: 5px;
    height: 20px;
    padding: 0 7px;
    border: 1px solid color-mix(in srgb, var(--accent) 60%, transparent);
    border-radius: 5px;
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--tx-blue);
    font: inherit;
    cursor: pointer;
  }
  .portchip.both {
    border-color: color-mix(in srgb, var(--dot-amber) 50%, transparent);
    background: none;
    color: var(--tx-amber);
  }
  .portchip:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .hssh {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    color: var(--tx-amber);
    font-size: 11px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .head :is(.hb, .st) {
    flex: none;
  }
  .hb.hkick {
    width: auto;
    padding: 0 6px;
    font-size: 11px;
  }
  .hsaver {
    flex: none;
    padding: 0 4px;
    border: 1px solid var(--line);
    border-radius: 3px;
    color: var(--tx-blue);
    font-size: 10px;
    line-height: 2;
  }
  .hb {
    padding: 0 5px;
    border: 0;
    border-radius: 3px;
    background: none;
    color: var(--muted);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .hb:hover {
    background: var(--line);
    color: var(--fg);
  }
  .head .hb {
    visibility: hidden;
  }
  /* FR-99 P2: waiting cards are an action, not a tool: this one stays visible (with its count) */
  .head .hb.msgbox,
  .head .hb.jbtn {
    visibility: visible;
  }
  .tile:hover .head .hb,
  .head.on .hb,
  .head .hb:focus-visible {
    visibility: visible;
  }
  .bar.rest > * {
    visibility: hidden;
  }
  .tile:hover .bar.rest > *,
  .bar.rest:focus-within > *,
  /* pane name and account (FR-61) always shown: the neighboring pane stays clear on who it is and which account it uses */
  .bar.rest > .pname,
  .bar.rest > .pcode,
  .bar.rest > .acc {
    visibility: visible;
  }
  /* FR-56: finished agent block */
  .ended {
    position: absolute;
    inset: 6px 10px auto 10px;
    z-index: 3;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 6px 4px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--card);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .ended.withhead {
    top: calc(var(--head-h) + 6px);
  }
  .ended .mini {
    padding: 2px 8px;
    white-space: nowrap;
  }
  .ended code {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    font: 12px "SF Mono", Menlo, monospace;
  }
  .etitle {
    font-weight: 600;
    white-space: nowrap;
  }
  .bar {
    position: absolute;
    inset: auto 0 0 0;
    height: 26px;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 8px;
    border-top: 1px solid var(--line);
    font: 12px system-ui, -apple-system, sans-serif;
    /* FR-101 (5): chips give way by the bar's own width, folder first; the pane name stays and is cut last */
    container-type: inline-size;
    overflow: hidden;
  }
  .bar .pname {
    flex-shrink: 0;
    max-width: 45%;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .bar .chip.box.c-more {
    display: none;
  }
  @container (max-width: 1010px) {
    .bar .chip.box.c-cwd {
      display: none;
    }
    .bar .chip.box.c-more {
      display: inline-flex;
    }
  }
  @container (max-width: 620px) {
    .bar .chip.box.c-branch {
      display: none;
    }
  }
  /* the labelled doors (FR-99 P4) need ~710px with every label: shed the longest label first, then the next */
  @container (max-width: 900px) {
    .bar .chip.box.c-send .cl {
      display: none;
    }
  }
  /* measured 1 Jan 2027 (pen 199 review): from ~580 to ~960 px the bar ran past its edge on main too (by up to ~95 px);
     the ladder moved up: folder below 1010 px, "Tulis pesan panjang ⌘G" below 960, send label below 900, message label below 840 */
  @container (max-width: 960px) {
    .bar .chip.box.c-rich .cl {
      display: none;
    }
  }
  @container (max-width: 840px) {
    .bar .chip.box.c-msg .cl,
    .bar .chip.acc.c-acc {
      display: none;
    }
  }
  @container (max-width: 620px) {
    .bar .chip.box.c-task .cl {
      display: none;
    }
  }
  @container (max-width: 520px) {
    .bar .chip.box .cl {
      display: none;
    }
    .bar .chip.box.c-rich,
    .bar .chip.box.c-set {
      display: none;
    }
  }
  @container (max-width: 420px) {
    .bar .chip.box.c-diff {
      display: none;
    }
  }
  @container (max-width: 330px) {
    .bar .chip.pcode,
    .bar .chip.acc.c-acc,
    .bar .chip.box.c-attach {
      display: none;
    }
  }
  .chip {
    padding: 2px 8px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--muted);
    font: inherit;
    white-space: nowrap;
  }
  /* FR-61: pane account name */
  .chip.acc {
    border: 1px solid rgba(59, 130, 246, 0.5);
    color: var(--tx-blue);
  }
  /* outlined chips + icons like Warp's agent CLI toolbar */
  .chip.box {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 20px;
    padding: 0 7px;
    border: 1px solid var(--line);
    color: var(--fg);
  }
  .chip.box.quiet {
    max-width: 40%;
  }
  .chip.box.c-cwd.on {
    border-color: var(--accent);
  }
  .ic {
    flex: none;
    width: 12px;
    height: 12px;
  }
  button.chip:hover {
    background: var(--line);
    color: var(--fg);
  }
  .chip.changed {
    color: var(--tx-amber);
  }
  .chip.pname {
    color: var(--fg);
    font-weight: 600;
  }
  .chip.lim { background: var(--card); color: var(--tx-red); }
  .chip.pcode {
    flex-shrink: 0;
    color: var(--muted);
    font: 11px ui-monospace, Menlo, monospace;
  }
  input.pname {
    width: 140px;
    padding: 1px 6px;
  }
  .chip.quiet {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .grow {
    flex: 1;
  }
  .plus {
    color: var(--tx-green);
  }
  .minus {
    color: var(--tx-red);
  }
  .rich {
    position: absolute;
    inset: auto 12px 40px 12px;
    z-index: 4; /* above the pane's waiting cards (.cards, 3): the user opened it on purpose */
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 10px 12px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.3);
  }
  .rhead {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .rto {
    color: var(--muted);
    font-size: 12px;
  }
  .rhead .n {
    margin-left: auto;
    font-family: "SF Mono", Menlo, monospace;
  }
  .rich textarea {
    width: 100%;
    box-sizing: border-box;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    font: 13px/1.4 "SF Mono", Menlo, monospace;
    resize: vertical;
    outline: none;
  }
  .rich textarea:focus {
    border-color: var(--tx-blue);
  }
  .rfiles {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .rfile {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 240px;
    padding: 2px 4px 2px 8px;
    border: 1px solid var(--line);
    border-radius: 4px;
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rfile button {
    padding: 0 3px;
    border: 0;
    background: none;
    color: var(--muted);
  }
  .rfile button:hover {
    color: var(--fg);
  }
  .rfoot {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .rerr {
    padding: 0 12px 6px;
    color: var(--tx-red);
    font-size: 12px;
  }
  .rhint {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    font-size: 12px;
  }
  .dead {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    color: var(--muted);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .mini {
    padding: 4px 10px;
    border: 1px solid var(--btn-line);
    border-radius: 4px;
    background: var(--btn);
    color: var(--fg);
    font: inherit;
  }
  /* FR-119 Saran: the main button is solid blue, radius 8, no tint (same values as the recipe builder) */
  .mini.pri {
    border-color: var(--pri-line);
    border-radius: 8px;
    background: var(--pri-line);
    color: #fff;
  }
  .mini.pri:hover:not(:disabled) {
    background: color-mix(in srgb, var(--pri-line) 88%, #fff);
  }
  .mini.danger {
    border-color: rgba(220, 38, 38, 0.5);
    color: var(--tx-red);
  }
  .mini .keys {
    margin-left: 4px;
    font-size: 11px;
  }
  .mini:hover {
    background: var(--line);
  }
  .cards {
    position: absolute;
    inset: auto 12px 34px 12px;
    z-index: 3;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-height: calc(100% - 46px);
    overflow: auto;
  }
  .card {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border: 1px solid var(--tx-amber);
    border-radius: 6px;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  /* FR-131: news, not a question: gray, and it leaves the agent's input box and footer free */
  .cards.calm { bottom: 128px; pointer-events: none; }
  .card.both { flex-direction: row; gap: 12px; padding: 14px; border-color: var(--btn-line); border-radius: 10px; pointer-events: auto; }
  .card.both .bico { flex: none; color: var(--tx-amber); }
  .card.both .btxt { display: flex; flex: 1; flex-direction: column; gap: 5px; min-width: 0; }
  .card.both .btxt > b { font-size: 14px; }
  .card.both code { overflow-wrap: anywhere; font: 12px "SF Mono", Menlo, monospace; }
  .card.both .btxt > span:not(.acts) { color: var(--muted); }
  .card.both .acts { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 6px; }
  .card.both .mini { display: inline-flex; align-items: center; gap: 6px; }
  .cards .card.both .mini.look { border-color: var(--btn-line); background: var(--btn); }
  .card.limit { border-color: var(--dot-amber); background: color-mix(in srgb, var(--tx-amber) 5%, var(--card)); }
  .card.limit .chead { display: flex; align-items: center; gap: 8px; }
  .card.limit > small { color: var(--muted); }
  .card.limit .lheld { margin-top: 6px; font-size: 13px; }
  .card.limit .lmsgs { display: flex; flex-direction: column; border: 1px solid var(--line); border-radius: 8px; overflow: hidden; }
  .card.limit .lmsgs > span { padding: 7px 10px; font-size: 12.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .card.limit .lmsgs > span + span { border-top: 1px solid var(--line); }
  .card.limit .lmsgs small { color: var(--muted); margin-right: 6px; }
  .card.limit .lopts { display: grid; grid-template-columns: repeat(auto-fit, minmax(140px, 1fr)); gap: 8px; margin-top: 6px; }
  .card.limit .lopt { display: flex; flex-direction: column; align-items: flex-start; gap: 4px; padding: 10px 12px; border: 1px solid var(--line); border-radius: 8px; background: var(--card); color: var(--fg); font: inherit; text-align: left; cursor: pointer; }
  .card.limit .lopt.on { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 12%, var(--bg)); }
  .card.limit .lopt small { color: var(--muted); }
  .card.login { border-color: var(--dot-amber); background: color-mix(in srgb, var(--tx-amber) 5%, var(--card)); }
  .card.login .chead { display: flex; align-items: center; gap: 8px; }
  .card.login > small { color: var(--muted); }
  .card.login .lcmd { display: flex; align-items: center; gap: 8px; margin-top: 6px; padding: 6px 6px 6px 12px; border: 1px solid var(--line); border-radius: 8px; background: var(--bg); }
  .card.login .lcmd code { flex: 1; font: 12.5px "SF Mono", Menlo, monospace; }
  /* FR-119 pen 74/78: a card that waits for the user's OK is amber, with a headline */
  .card.need {
    border-color: var(--dot-amber);
  }
  .card.need .chead {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .card.need .chead b {
    font-size: 14px;
  }
  .card.need > small {
    color: var(--muted);
  }
  .card.need blockquote {
    margin: 0;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--bg);
    font: 13px/1.5 "SF Mono", Menlo, monospace;
  }
  .cards .mini:not(.pri):not(.danger) {
    border-color: transparent;
    background: var(--field);
  }
  .card.need .mini.pri {
    border-color: var(--need-btn);
    background: var(--need-btn);
    color: var(--need-fg);
  }
  .card.offer {
    display: flex;
    align-items: center;
    gap: 12px;
    border-color: var(--accent);
  }
  .card.offer .otxt {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: 2px;
  }
  .card.offer .otxt small {
    overflow: hidden;
    color: var(--muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* FR-99 P2: the front card is whole, the rest fold under it (the message text is quoted, like any card's body) */
  .cards .cnt {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 4px;
    padding: 4px 8px;
    border-radius: 5px;
    background: var(--card);
    color: var(--tx-amber);
    font: 600 11.5px system-ui, -apple-system, sans-serif;
    font-weight: 600;
  }
  .cards .cnt small {
    margin-left: auto;
    color: var(--muted);
    font-weight: 400;
    font: 400 10.5px system-ui, -apple-system, sans-serif;
  }
  .card blockquote {
    margin: 0;
    max-height: 120px;
    overflow: auto;
    padding: 6px 9px;
    border-left: 2px solid var(--line);
    background: var(--bg);
    color: var(--fg);
    font-size: 12.5px;
    white-space: pre-wrap;
  }
  .cards .peek {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
    border: 1px solid rgba(217, 119, 6, 0.35);
    border-radius: 6px;
    background: var(--card);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .cards .peek .psum {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .cards .peek .dot {
    flex: none;
    margin: 0;
  }
  .acts {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
  .paused {
    position: absolute;
    top: 8px;
    left: 50%;
    transform: translateX(-50%);
    z-index: 6;
    padding: 4px 12px;
    border: 1px solid var(--tx-amber);
    border-radius: 999px;
    background: var(--card);
    color: var(--tx-amber);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .paused.reconn {
    border-color: var(--bd, currentColor);
    color: inherit;
    opacity: 0.8;
  }
  .compose {
    min-width: 420px;
  }
  /* FR-57: @ list and hand-off bar, docked at the bottom of the pane (above the agent toolbar) */
  .mention,
  .lempar {
    position: absolute;
    left: 10px;
    bottom: 8px;
    z-index: 4;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.25);
  }
  .mention {
    min-width: 260px;
  }
  .mention .opt {
    grid-template-columns: 18px 1fr auto;
  }
  .mention .mhead {
    padding: 6px 8px 2px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
  }
  .mention .mname small {
    color: var(--muted);
  }
  .lempar {
    right: 10px;
    gap: 6px;
  }
  .mention.withbar,
  .lempar.withbar {
    bottom: 34px;
  }
  /* @ list from the input editor: above the editor box */
  .mention.withedit {
    bottom: 94px;
  }
  .mention.withedit.withbar {
    bottom: 120px;
  }
  .lempar .to {
    font-weight: 600;
  }
  .lempar textarea {
    padding: 6px 8px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--bg);
    color: var(--fg);
    font: 13px/1.4 "SF Mono", Menlo, monospace;
    resize: vertical;
    outline: none;
  }
  .targets {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 200px;
    overflow-y: auto;
  }
  .targets .opt {
    grid-template-columns: 10px 1fr auto;
  }
  .tpldlg {
    top: 45%;
    width: min(760px, 92%);
    gap: 12px;
  }
  .tpltask {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .tpltask textarea {
    resize: vertical;
  }
  .wfiles {
    display: flex;
    flex-direction: column;
    max-height: 240px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 8px;
  }
  .wfiles > * {
    padding: 8px 12px;
    font-size: 12px;
  }
  .wfiles > * + * {
    border-top: 1px solid var(--line);
  }
  .wf {
    display: flex;
    align-items: baseline;
    gap: 10px;
  }
  .wf code {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .wst {
    width: 12px;
    font: 600 12px ui-monospace, monospace;
    color: var(--tx-amber);
  }
  .wst.st-A {
    color: var(--tx-green);
  }
  .wst.st-D {
    color: var(--tx-red);
  }
  .wadd,
  .wdel {
    font: 12px ui-monospace, monospace;
    font-style: normal;
  }
  .wadd {
    color: var(--tx-green);
  }
  .wdel {
    color: var(--tx-red);
  }
  .wkeep {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    color: var(--muted);
    font-size: 12px;
  }
  .confirm.ask.quitdlg {
    width: min(600px, 92%);
    max-width: none;
  }
  .quitdlg .qrows {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line);
    border-radius: 10px;
  }
  .quitdlg .qrow {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 14px;
    border-top: 1px solid var(--line);
  }
  .quitdlg .qrow:first-child {
    border-top: 0;
  }
  .quitdlg .qrow.lost {
    color: var(--muted);
  }
  .quitdlg .two {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .quitdlg .two small,
  .quitdlg .qrem {
    color: var(--muted);
    font-size: 12px;
  }
  .quitdlg .stay {
    font-weight: 600;
  }
  .quitdlg .stay.warn {
    color: var(--tx-amber);
  }
  .quitdlg .stay.ok {
    color: var(--tx-green);
  }
  .quitdlg .qrem {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-right: auto;
  }
  .quitdlg .mini:disabled {
    opacity: 0.45;
  }
  .handdlg .hrow {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: 10px;
  }
  .handdlg .hbox {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 52px;
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--field);
    color: var(--fg);
    font: inherit;
  }
  .handdlg select.hbox {
    border-color: var(--accent);
  }
  .handdlg .two {
    display: flex;
    flex-direction: column;
  }
  .handdlg .two small {
    color: var(--muted);
  }
  /* no target picked yet: Kirim must not look ready */
  .handdlg .mini:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .handdlg .hsumhd {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
  }
  .handdlg .hsumhd small,
  .handdlg .hheld {
    color: var(--muted);
    font-size: 12px;
  }
  .handdlg .hheld {
    margin-right: auto;
  }
  .handdlg .hsum {
    display: flex;
    flex-direction: column;
    /* all six fields full still fit a 720 px window: the table scrolls, the buttons stay on screen */
    max-height: max(160px, calc(100vh - 440px));
    overflow-y: auto;
    border: 1px solid var(--line);
    border-radius: 10px;
  }
  .handdlg .hsum label {
    display: grid;
    grid-template-columns: 118px 1fr;
    align-items: start;
    gap: 12px;
    padding: 8px 12px;
    border-top: 1px solid var(--line);
  }
  .handdlg .hsum label:first-child {
    border-top: 0;
  }
  .handdlg .hsum label > span {
    padding-top: 2px;
    color: var(--muted);
    font-size: 12px;
  }
  .handdlg .hsum textarea,
  .handdlg .hsum select {
    width: 100%;
    padding: 2px 0;
    border: 0;
    background: transparent;
    color: var(--fg);
    font: inherit;
    resize: none;
    field-sizing: content;
    max-height: 7.5em;
    overflow-y: auto;
  }
  .handdlg .hsum select {
    width: auto;
  }
  .handdlg .hsum .st-partial {
    color: var(--tx-amber);
  }
  .handdlg .hsum .st-done {
    color: var(--tx-green);
  }
  .handdlg .hsum .st-blocked {
    color: var(--tx-red);
  }
  .briefdlg .bnote {
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    color: var(--muted);
    font-size: 12px;
  }
  .briefdlg .bwords {
    margin-right: auto;
  }
  .briefdlg {
    width: min(560px, 92%);
  }
  .quitdlg .thd,
  .tpldlg .thd,
  .handdlg .thd,
  .briefdlg .thd {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .tpls {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 8px;
  }
  .tplc {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: none;
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
    text-align: left;
    cursor: pointer;
  }
  .tplc.on {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, var(--bg));
  }
  .roles {
    border: 1px solid var(--line);
    border-radius: 10px;
    overflow: hidden;
  }
  .rhead {
    font-size: 13px;
  }
  .rrow {
    display: grid;
    grid-template-columns: 18px 1fr 180px;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
    border-top: 1px solid var(--line);
  }
  .rrow:first-child {
    border-top: 0;
  }
  .rrow .rwho {
    display: flex;
    min-width: 0;
    flex-direction: column;
    gap: 2px;
  }
  .rrow .rtop {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .rrow .rname {
    min-width: 0;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--muted);
    font: 12px "SF Mono", Menlo, monospace;
    outline: none;
  }
  .rrow .rname:focus {
    color: var(--fg);
  }
  .rrow .edit {
    min-width: 0;
    font-size: 12px;
  }
  .rrow .lim {
    font-size: 12px;
  }
  .lim.lock {
    color: var(--tx-green);
  }
  .lim.warn {
    color: var(--tx-amber);
  }
  .lim.edit {
    color: var(--muted);
  }
  .brief {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .brief .m {
    font-size: 11px;
  }
  .brief textarea {
    resize: vertical;
    font: 12px/1.5 "SF Mono", Menlo, monospace;
  }
  .tpldlg .acts .m {
    flex: 1;
    font-size: 11px;
  }
  .chip.rwarn {
    color: var(--tx-amber);
  }
  /* .confirm comes later in this file and sets its own top */
  .confirm.wtdlg {
    top: 50%;
    width: min(460px, 86%);
    max-height: calc(100% - 32px);
    box-sizing: border-box;
    overflow-y: auto;
    gap: 10px;
  }
  .wtdlg label {
    display: flex;
    flex-direction: column;
    gap: 4px;
    color: var(--muted);
    font-size: 12px;
  }
  .wtdir {
    display: flex;
    gap: 6px;
  }
  .wtdir .edit {
    flex: 1;
    min-width: 0;
  }
  .wtdir .mini {
    display: grid;
    place-items: center;
    padding: 0 8px;
  }
  .wtdlg .edit {
    color: var(--fg);
    font: 12px "SF Mono", Menlo, monospace;
  }
  .wtdlg .note {
    padding: 6px 8px;
    border-radius: 5px;
    background: rgba(255, 255, 255, 0.03);
    font-size: 11px;
  }
  .wtdlg .err {
    color: var(--tx-red);
    font-size: 12px;
  }
  .wtdlg .files {
    max-height: 30vh;
    margin: 0;
    overflow: auto;
    font: 11px "SF Mono", Menlo, monospace;
  }
  /* Gembala.pen 03: 560 px box at the top center, outlined search row, titled groups, full blue selected row */
  .palette {
    top: 96px;
    width: min(560px, 86%);
    padding: 0;
    gap: 0;
    border-radius: 10px;
    overflow: hidden;
  }
  .psearch {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--line);
    color: var(--muted);
  }
  .pfind {
    flex: none;
    width: 13px;
    height: 13px;
  }
  .psearch .edit {
    flex: 1;
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--fg);
    font: inherit;
    outline: none;
  }
  .psearch .esc {
    flex: none;
    padding: 1px 5px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: none;
    color: var(--muted);
    font: 11px "SF Mono", Menlo, monospace;
    cursor: pointer;
  }
  .pallist {
    display: flex;
    flex-direction: column;
    gap: 0;
    max-height: 50vh;
    padding: 2px 0 6px;
    overflow-y: auto;
  }
  .ph {
    padding: 8px 12px 4px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .palette .opt {
    grid-template-columns: 16px 1fr auto;
    padding: 5px 12px;
    border-radius: 0;
  }
  .palette .opt.on {
    background: var(--pri-bg);
    color: var(--pri-fg);
  }
  .palette .opt.on :is(.keys, .pico, .aico) {
    color: inherit;
  }
  .pico {
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .plbl {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pempty {
    padding: 10px 12px;
    color: var(--muted);
    font-size: 12px;
  }
  .pfoot {
    padding: 7px 12px;
    border-top: 1px solid var(--line);
    color: var(--muted);
    font-size: 11px;
  }
  .compose textarea {
    padding: 6px 8px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--bg);
    color: var(--fg);
    font: 12px "SF Mono", Menlo, monospace;
  }
  .inline {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--muted);
    font-size: 12px;
  }
  .err {
    color: var(--tx-red);
    font-size: 12px;
  }
  /* pen 01: welcome card, also used inside the Start panel (.wcard) */
  .welcome {
    width: min(520px, 90%);
    box-sizing: border-box;
    gap: 8px;
    padding: 16px 18px;
  }
  .wcard {
    display: flex;
    flex-direction: column;
    margin-bottom: 16px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--card);
    color: var(--fg);
    pointer-events: auto;
  }
  .wtitle {
    font-size: 14px;
  }
  .wm {
    margin-top: 2px;
    color: var(--muted);
  }
  .wrow {
    display: flex;
    align-items: baseline;
    gap: 4px;
  }
  .wver {
    margin-left: auto;
    color: var(--muted);
    font: 11px "SF Mono", Menlo, monospace;
  }
  .wver.untested {
    color: var(--tx-amber);
  }
  /* FR-99 P1: title + close, agent buttons (first one lit), install rows */
  .whead {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .wopen {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: transparent;
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .wopen:hover,
  .wopen.pri {
    border-color: var(--accent);
  }
  .wopen small {
    display: block;
    color: var(--muted);
  }
  /* FR-119 pen 94 */
  .modeq {
    position: fixed;
    inset: 0;
    z-index: 30;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    background: var(--bg);
    color: var(--fg);
    padding: 24px;
  }
  /* FR-119 pen 95 */
  .wacc {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line);
    border-radius: 10px;
    overflow: hidden;
  }
  .winst {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 10px 12px;
    border-top: 1px solid var(--line);
  }
  .winst:first-child {
    border-top: 0;
  }
  .winst.open {
    background: var(--card);
  }
  .winst small {
    display: block;
    color: var(--muted);
  }
  .wcmdrow {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--bg);
  }
  .wcmdrow .wcmd {
    flex: 1;
    color: var(--fg);
    font-size: 12px;
  }
  .wnote {
    color: var(--muted);
  }
  .wfoot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .wlink {
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .wlink:hover {
    color: var(--fg);
  }
  .modeq h1 {
    margin: 0;
    font-size: 28px;
    font-weight: 600;
  }
  .modeq .msub {
    margin: 0;
    color: var(--muted);
    font-size: 14px;
  }
  .mcards {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 420px));
    gap: 20px;
    margin: 22px 0 18px;
  }
  .mcard {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 18px;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--card);
  }
  .mcard > b {
    margin-top: 10px;
    font-size: 17px;
  }
  .mcard > small {
    color: var(--muted);
    font-size: 13px;
  }
  .mpv {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-height: 196px;
    padding: 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--bg);
  }
  .mpv.term {
    font: 12px "SF Mono", Menlo, monospace;
  }
  .mpv .ok { color: var(--tx-green); }
  .mpv .dim { color: var(--muted); }
  .mpv .cc { color: var(--tx-claude); }
  .mpv.easy small {
    color: var(--muted);
    margin-bottom: 4px;
  }
  .pvb {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--field);
    font-size: 13px;
  }
  .mbtn {
    margin-top: 14px;
    padding: 9px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--field);
    color: var(--fg);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }
  .mbtn:hover {
    border-color: var(--accent);
  }
  @media (max-width: 760px) {
    .mcards { grid-template-columns: minmax(0, 420px); }
  }
  .scol.gone {
    display: none;
  }
  .wdir {
    align-items: center;
    gap: 8px;
    color: var(--muted);
  }
  .wrow.inst {
    align-items: center;
    gap: 6px;
  }
  .wrow.inst .grow {
    flex: 1;
    min-width: 0;
  }
  .wcmd {
    display: block;
    color: var(--muted);
    font: 11px "SF Mono", Menlo, monospace;
  }
  .wkey {
    flex: none;
    width: 80px;
    margin-right: 6px;
    padding: 1px 6px;
    border: 1px solid var(--line);
    border-radius: 3px;
    font: 11px "SF Mono", Menlo, monospace;
  }
  /* FR-129 (5), pen 199: each pane is a rounded box, 6 px apart (a 3 px clear border on every side), blue when focused in a split */
  .tile {
    --head-h: 40px;
    position: absolute;
    box-sizing: border-box;
    overflow: hidden;
    border: 3px solid transparent;
    border-radius: 11px;
    background-clip: padding-box;
  }
  .tile.slim {
    --head-h: 26px;
  }
  .tile::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: 6;
    border: 1px solid var(--line);
    border-radius: 8px;
    pointer-events: none;
  }
  .tile.cur::before {
    border-color: var(--tx-blue);
  }
  /* dim with a thin overlay, not opacity: opacity forces a GPU layer the size of the pane */
  .tile.dim::after {
    content: "";
    position: absolute;
    inset: 0;
    background: var(--dim);
    pointer-events: none;
  }
  /* above the editor, cards, and bar (z-index 3): the divider runs all the way down, input doesn't join across panes */
  .divider {
    position: absolute;
    z-index: 4;
  }
  /* garis 1px, area tangkap 7px */
  .divider.row {
    margin-left: -3px;
    width: 7px !important;
    cursor: col-resize;
    background: linear-gradient(to right, transparent 3px, var(--line) 3px, var(--line) 4px, transparent 4px);
  }
  .divider.col {
    margin-top: -3px;
    height: 7px !important;
    cursor: row-resize;
    background: linear-gradient(to bottom, transparent 3px, var(--line) 3px, var(--line) 4px, transparent 4px);
  }
  /* the divider lights up on touch: clearly draggable */
  .divider.row:hover {
    background: linear-gradient(to right, transparent 3px, var(--muted) 3px, var(--muted) 4px, transparent 4px);
  }
  .divider.col:hover {
    background: linear-gradient(to bottom, transparent 3px, var(--muted) 3px, var(--muted) 4px, transparent 4px);
  }
  .confirm {
    position: absolute;
    left: 50%;
    top: 40%;
    transform: translate(-50%, -50%);
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 20px 24px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--card);
    box-shadow: 0 16px 48px rgba(0, 0, 0, 0.35);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
    z-index: 8; /* dialogs and palette above the pane dividers (4) and side panels (5) */
  }
  /* FR-119 pen 73/76/93/107/108: every dialog has a larger rounded box and a 17px question title */
  .confirm > b:first-child,
  .confirm .thd > b,
  .confirm .ctitle {
    font-size: 17px;
    font-weight: 600;
  }
  .confirm.over {
    z-index: 11;
  }
  /* FR-103: the window recedes behind the notes card. Same colour as the page, so dark dims and light washes out
     from the tokens already there; above the rail (6) and side panels (5), below the cards (8) */
  .wnveil {
    position: fixed;
    inset: 0;
    z-index: 7;
    background: color-mix(in srgb, var(--bg) 55%, transparent);
  }
  /* pen 13: confirmation card = bold title, body, Batal · Esc / main action */
  .confirm.ask {
    width: min(440px, 90%);
    box-sizing: border-box;
    gap: 10px;
    padding: 14px 16px;
  }
  .confirm.whatsnew {
    width: min(620px, 90vw);
    max-height: 70vh;
    box-sizing: border-box;
    padding: 16px 20px;
    gap: 12px;
  }
  .wnhead {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .wnhead .wnskip {
    color: var(--muted);
    font-size: 12px;
  }
  .wnbody {
    overflow: auto;
    min-height: 0;
    line-height: 1.5;
  }
  .wnbody ul {
    margin: 8px 0 16px;
    padding-left: 22px;
  }
  .wnbody li + li { margin-top: 6px; }
  .wnbody h3 { margin: 14px 0 0; font-size: 13px; }
  .wnbody .bold { font-weight: 700; }
  .wnbody .code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .ctitle {
    font-size: 14px;
  }
  /* not modal: sits near the top so a real confirmation in the middle stays visible */
  .confirm.warn {
    top: 48px;
    transform: translateX(-50%);
    border-color: var(--tx-amber);
  }
  .picker {
    min-width: 320px;
    gap: 2px;
  }
  .opt {
    display: grid;
    grid-template-columns: 18px 1fr auto;
    gap: 10px;
    align-items: center;
    padding: 6px 8px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg);
    font: inherit;
    text-align: left;
  }
  .opt.on {
    background: var(--line);
  }
  .num {
    color: var(--muted);
    font: 12px "SF Mono", Menlo, monospace;
  }
  .url {
    max-width: 60vw;
    overflow-wrap: anywhere;
    font: 12px "SF Mono", Menlo, monospace;
  }
  .keys,
  .zoom {
    color: var(--muted);
    font-size: 12px;
  }
  .zoom {
    position: absolute;
    right: 12px;
    bottom: 6px;
    font-family: system-ui, -apple-system, sans-serif;
    z-index: 3;
  }
  .error {
    color: var(--tx-red);
    font: 13px Menlo, monospace;
    padding: 8px 12px;
  }
</style>
