<script lang="ts">
  // FR-114 / SEC-44: Add a machine (Gembala.pen 87 = Gembala isn't there yet, 183 = it is).
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { call } from "./daemon";
  import { evaluateHostFlow, hostNameOk, installCmd, LINGER_CMD, sshTarget, tsRows, tsTarget, tsUserOk, type HostCheck, type SshHost, type TsPeer } from "./hosts";
  import { errText, i18n, loc, t } from "./i18n/state.svelte";

  let {
    appVer,
    onTerminal,
    onAdded,
    onClose,
    known = [],
  }: {
    appVer: string;
    onTerminal: (cmd: string) => void;
    onAdded: (h: { name: string; bin: string; label: string }) => void;
    onClose: () => void;
    known?: string[]; // already added
  } = $props();

  let label = $state(""); // the name in the sidebar; empty = the ssh name
  let names = $state<SshHost[]>([]);
  let aliasAddrs = $state<string[]>([]); // HostName of ssh aliases already added: the same machine seen from Tailscale
  let namesReady = $state(false);
  onMount(async () => {
    const all = (await invoke<SshHost[]>("host_names").catch(() => [])) ?? [];
    names = all.filter((h) => !known.includes(h.name));
    aliasAddrs = all.filter((h) => known.includes(h.name) && h.addr).map((h) => h.addr);
    namesReady = true;
    pickDefault();
  });

  let name = $state("");
  let checking = $state(false);
  let pairing = $state(false);
  let check = $state<HostCheck | null>(null);
  let checkError = $state("");
  let pairStatus = $state<"paired" | "pending" | null>(null);
  /// TECH 79.5 (pen 242): the Macs this host trusts, as it named them to the one left waiting
  let pairActive = $state<{ name: string; since: number }[]>([]);
  let pairError = $state("");
  let copied = $state("");
  let runSeq = 0;
  let took = $state(0); // ms until the host answered
  let installing = $state(false);
  let installErr = $state("");

  const trimmed = $derived(name.trim());
  const valid = $derived(hostNameOk(trimmed));
  // a picked name keeps the whole list on screen; typing narrows it
  const shown = $derived(names.some((h) => h.name === trimmed) ? names : names.filter((h) => `${h.name} ${sshTarget(h)}`.toLowerCase().includes(trimmed.toLowerCase())));
  const busy = $derived(checking || pairing || installing);
  const view = $derived(
    evaluateHostFlow({
      name: trimmed,
      appVer,
      checking,
      pairing,
      check,
      checkError,
      pairStatus,
      pairError,
    }),
  );

  function resetState() {
    runSeq += 1;
    checking = false;
    pairing = false;
    check = null;
    checkError = "";
    pairStatus = null;
    pairActive = [];
    pairError = "";
    copied = "";
    installErr = "";
  }

  // FR-124 (3), pen 148 (TECH 74.6): machines in the user's tailnet, still reached over the user's own ssh
  let tab = $state<"ts" | "ssh">("ssh");
  let touched = false; // the user picked a tab: a late Tailscale answer doesn't switch it
  let tsPeers = $state<TsPeer[]>([]);
  let peer = $state<TsPeer | null>(null);
  let tsUser = $state("");
  const rows = $derived(tsRows(tsPeers, [...known, ...aliasAddrs]));
  const ran = $derived(checking || pairing || installing || !!check || !!checkError);
  const reload = () => call("tailscale.check").catch(() => {});
  onMount(() => {
    const off = listen<any>("daemon", ({ payload }) => {
      if (payload.event !== "tailscale.changed" || (payload.host && payload.host !== "local")) return;
      const v = payload.params;
      tsPeers = v?.state === "on" ? (v.peers ?? []) : [];
      pickDefault();
    });
    void reload();
    return () => void off.then((f) => f());
  });
  /// both answers are async: nothing is picked before the ssh aliases are known, or an added machine could be picked
  function pickDefault() {
    if (!namesReady) return;
    if (peer && !rows.some((r) => r.pick && r.ip === peer!.ip)) peer = null;
    peer ??= rows.find((r) => r.pick) ?? null;
    if (!touched && !trimmed && peer) tab = "ts";
  }
  function pickTab(t: "ts" | "ssh") {
    touched = true;
    if (t === tab) return;
    tab = t;
    name = "";
    label = "";
    resetState();
  }
  function tsConnect() {
    if (!peer?.ip || !tsUserOk(tsUser.trim()) || busy) return;
    name = tsTarget(peer.ip, tsUser.trim());
    label = peer.name;
    void runCheck();
  }
  function since(iso?: string | null): string {
    const ms = iso ? Date.parse(iso) : NaN;
    if (!(ms > 0)) return "";
    const f = new Intl.RelativeTimeFormat(loc(), { numeric: "auto" });
    const m = (ms - Date.now()) / 60000;
    return Math.abs(m) < 60 ? f.format(Math.round(m), "minute") : Math.abs(m) < 1440 ? f.format(Math.round(m / 60), "hour") : f.format(Math.round(m / 1440), "day");
  }

  async function copyCmd(cmd: string) {
    const ok = await invoke("copy_text", { text: cmd }).then(() => true, () => false);
    copied = ok ? cmd : "";
  }

  async function runCheck() {
    if (!valid || busy) return;
    resetState();
    const seq = runSeq;
    const target = trimmed;
    checking = true;
    const t0 = performance.now();
    let res: HostCheck;
    try {
      res = await invoke<HostCheck>("host_check", { name: target });
    } catch (e) {
      if (seq !== runSeq) return;
      checking = false;
      checkError = String(e);
      return;
    }
    if (seq !== runSeq) return;
    checking = false;
    took = performance.now() - t0;
    check = res;

    // Evaluate check before pairing: missing binary or older version stops here.
    const afterCheck = evaluateHostFlow({ name: target, appVer, check: res });
    if (afterCheck.card === "install" || afterCheck.card === "outdated") return;

    pairing = true;
    try {
      const r = await invoke<{ status: string; active?: { name: string; since: number }[] }>("host_pair", { name: target, bin: afterCheck.bin });
      if (seq !== runSeq) return;
      pairStatus = r.status === "pending" ? "pending" : "paired";
      pairActive = r.active ?? [];
    } catch (e) {
      if (seq !== runSeq) return;
      pairError = String(e);
    } finally {
      if (seq === runSeq) pairing = false;
    }
  }

  /// TECH 62.7: only from this click; the host is checked again right after
  async function install() {
    if (busy) return;
    const seq = runSeq;
    installErr = "";
    installing = true;
    const e = await invoke("host_install", { name: trimmed }).then(() => "", String);
    installing = false;
    if (seq !== runSeq) return;
    if (e) return void (installErr = e);
    await runCheck();
    // "install and connect": nothing left to say, so it is added right away
    if (seq + 1 === runSeq && view.card === "paired") finish();
  }

  function finish() {
    if (!view.canAdd) return;
    onAdded({ name: trimmed, bin: view.bin, label });
  }

  // the card opens under the step it is about; "paired" is a note below the list
  const CARD_STEP: Record<string, string> = { ssh_interactive: "ssh", ssh_error: "ssh", install: "gembala", outdated: "gembala", linger: "linger", pair_pending: "pair", pair_error: "pair" };
  type Step = (typeof view.steps)[number];
  function stepLabel(s: Step): string {
    const host = trimmed || "host";
    if (s.id === "ssh") return t("host.step.ssh");
    if (s.id === "linger") return t("host.step.linger");
    if (s.id === "gembala") return t(view.card === "install" ? "host.step.missing" : view.card === "outdated" ? "host.step.old" : s.state === "ok" ? "host.step.there" : "host.step.gembala", { host });
    return t(s.state === "busy" ? "host.step.pairing" : s.state === "ok" ? "host.step.known" : "host.step.pair", { host });
  }
  function stepDetail(s: Step): string {
    if (s.state === "busy") return t("host.det.busy");
    if (s.id === "ssh" && s.state === "ok") return t("tile.secs", { n: (took / 1000).toLocaleString(i18n.lang, { maximumFractionDigits: 1 }) });
    if (s.id === "gembala" && view.card === "install") return t("host.det.you");
    if (s.id === "gembala" && s.state === "ok") return [view.remoteVer, [view.os === "Darwin" ? "macOS" : view.os, check?.arch].filter(Boolean).join(" ")].filter(Boolean).join(", ");
    if (s.id === "linger" && s.detail) return t(s.detail === "no" ? "host.det.off" : "host.det.on");
    if (s.id === "pair" && s.state === "warn") return t("host.det.approve");
    return s.detail;
  }

  // ponytail: own paths; use the rework's Icon.svelte once it is on main and has these
  const ring = "M2 12a10 10 0 1 0 20 0a10 10 0 1 0-20 0";
  const PATH = {
    search: "M3 11a8 8 0 1 0 16 0a8 8 0 1 0-16 0M21 21l-4.3-4.3",
    server: "M4 2h16a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zM4 14h16a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-4a2 2 0 0 1 2-2zM6 6h.01M6 18h.01",
    check: "M20 6 9 17l-5-5",
    x: "M18 6 6 18M6 6l12 12",
    ok: `${ring}M9 12l2 2 4-4`,
    idle: ring,
    fail: `${ring}M15 9l-6 6M9 9l6 6`,
    warn: `${ring}M12 8v4M12 16h.01`,
    info: `${ring}M12 16v-4M12 8h.01`,
    busy: "M12 2v4M16.2 7.8l2.9-2.9M18 12h4M16.2 16.2l2.9 2.9M12 18v4M4.9 19.1l2.9-2.9M2 12h4M4.9 4.9l2.9 2.9",
    download: "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3",
    box: "M21 8 12 3 3 8v8l9 5 9-5zM3 8l9 5 9-5M12 13v8",
    folder: "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-8l-2-3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2z",
    shield: "M20 13c0 5-3.5 7.5-8 9-4.5-1.5-8-4-8-9V6c3 0 5.500-1.200 8-3.500 2.500 2.300 5 3.500 8 3.500zM9 12l2 2 4-4",
    copy: "M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2V10a2 2 0 0 1 2-2zM4 16a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2",
    radio: `${ring}M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6`,
    dash: "M7 12h10",
    laptop: "M4 5h16v10H4zM2 19h20",
    reload: "M21 12a9 9 0 1 1-2.6-6.4M21 3v6h-6",
    key: "M2 16.500a5.500 5.500 0 1 0 11 0a5.500 5.500 0 1 0-11 0M11.400 12.600 21 3M16 8l3 3",
  };

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      onClose();
    } else if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      if ((e.target as HTMLElement).tagName === "BUTTON") return void (e.target as HTMLElement).click();
      if (view.canAdd) finish();
      else if (tab === "ts" && !ran) tsConnect();
      else runCheck();
    }
  }
</script>

{#snippet ico(name: keyof typeof PATH)}
  <svg class="i" class:spin={name === "busy"} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={PATH[name]} /></svg>
{/snippet}

{#snippet card()}
  {#if view.card === "ssh_interactive"}
    <div class="box warn">
      <p>{t("host.card.sshAuth")}</p>
      {#if view.detail}<pre class="mono">{view.detail}</pre>{/if}
      {#if view.terminalCmd}
        <div class="box-acts">
          <button class="mini go" onclick={() => onTerminal(view.terminalCmd!)}>{t("host.card.openTerm")}</button>
        </div>
      {/if}
    </div>
  {:else if view.card === "ssh_error"}
    <div class="box bad">
      <p>{t("host.card.sshErr", { host: trimmed })}</p>
      {#if view.detail}<pre class="mono">{view.detail}</pre>{/if}
    </div>
  {:else if view.card === "install"}
    <div class="box warn">
      {#if check?.install === ""}
        <b>{t("host.card.askInstall")}</b>
        <p class="why">{@render ico("box")}{t("host.card.what", { ver: appVer, arch: check.arch ?? "" })}</p>
        <p class="why">{@render ico("folder")}{t("host.card.where")}</p>
        <p class="why">{@render ico("shield")}{t("host.card.only", { host: trimmed })}</p>
      {:else}
        <p>{t("host.card.install", { ver: appVer, host: trimmed })}</p>
      {/if}
      {#if view.os === "Darwin"}
        {@const cmd = "brew install ahanif52/gembala/gembala"}
        <div class="cmdrow">
          <code class="mono">{cmd}</code>
          <button class="mini" onclick={() => copyCmd(cmd)}>{copied === cmd ? t("common.copied") : t("host.copy")}</button>
        </div>
      {/if}
      {#if check?.install === ""}
        <div class="box-acts">
          <button class="mini amber" disabled={installing} onclick={install}>{@render ico("download")}{t(installing ? "host.installing" : "host.install")}</button>
          <button class="mini" onclick={() => copyCmd(installCmd(trimmed, appVer))}>{@render ico("copy")}{copied === installCmd(trimmed, appVer) ? t("common.copied") : t("host.installSelf")}</button>
        </div>
      {:else if check?.install && view.os !== "Darwin"}
        <p class="sub">{errText(check.install)}</p>
      {/if}
      {#if installErr}<p class="err" role="alert">{errText(installErr)}</p>{/if}
    </div>
  {:else if view.card === "outdated"}
    <div class="box bad">
      <p>{t("host.card.outdated", { ver: appVer, host: trimmed })}</p>
      {#if view.os === "Darwin"}
        {@const cmd = "brew upgrade gembala"}
        <div class="cmdrow">
          <code class="mono">{cmd}</code>
          <button class="mini" onclick={() => copyCmd(cmd)}>{copied === cmd ? t("common.copied") : t("host.copy")}</button>
        </div>
      {/if}
      {#if check?.install === ""}
        <div class="box-acts">
          <button class="mini go" disabled={installing} onclick={install}>{installing ? t("host.installing") : t("host.update", { host: trimmed })}</button>
        </div>
      {:else if check?.install && view.os !== "Darwin"}
        <p class="sub">{errText(check.install)}</p>
      {/if}
      {#if installErr}<p class="err" role="alert">{errText(installErr)}</p>{/if}
    </div>
  {:else if view.card === "linger"}
    <div class="box warn">
      <p>{t("host.card.linger", { host: trimmed })}</p>
      <div class="cmdrow">
        <code class="mono">{LINGER_CMD}</code>
        <button class="mini" onclick={() => copyCmd(LINGER_CMD)}>{copied === LINGER_CMD ? t("common.copied") : t("host.copy")}</button>
      </div>
    </div>
  {:else if view.card === "pair_pending"}
    {@const who = pairActive.find((a) => a.name)}
    {@const cmd = `ssh ${trimmed} ${view.bin || "gembala"} pairs reset`}
    <div class="box warn">
      <p>{who ? t("host.card.pendingWho", { name: who.name, date: who.since ? new Date(who.since * 1000).toLocaleDateString(loc(), { day: "numeric", month: "short", year: "numeric" }) : "?" }) : t("host.card.pending")}</p>
    </div>
    <!-- the trusted Mac may be gone for good: only the host's owner, over ssh, can start over -->
    <div class="box warn">
      <p><strong>{t("host.lost.title")}</strong></p>
      <p>{t("host.lost.sub")}</p>
      <div class="cmdrow">
        <code class="mono">{cmd}</code>
        <button class="mini" onclick={() => copyCmd(cmd)}>{copied === cmd ? t("common.copied") : t("host.copy")}</button>
      </div>
      <p class="sub">{t("host.lost.all", { host: trimmed })}</p>
      <p class="sub">{t("host.lost.agents", { host: trimmed })}</p>
    </div>
  {:else if view.card === "pair_error"}
    <div class="box bad">
      <p>{t("host.card.pairErr", { err: errText(view.detail) })}</p>
    </div>
  {/if}
{/snippet}

<div class="veil" role="presentation" onpointerdown={onClose}></div>
<div class="card" role="dialog" aria-modal="true" aria-label={t("host.title")} tabindex="-1" onkeydown={onKey}>
  <div class="head">
    <div><strong>{t("host.title")}</strong><p>{t("host.sub")}</p></div>
    <button class="x" aria-label={t("common.close")} onclick={onClose}>{@render ico("x")}</button>
  </div>

  {#if rows.length}
    <div class="tabs">
      <div class="seg" role="tablist">
        <button role="tab" aria-selected={tab === "ts"} class:on={tab === "ts"} disabled={busy} onclick={() => pickTab("ts")}>{t("host.tab.ts")}</button>
        <button role="tab" aria-selected={tab === "ssh"} class:on={tab === "ssh"} disabled={busy} onclick={() => pickTab("ssh")}>{t("host.tab.ssh")}</button>
      </div>
      {#if tab === "ts"}<button class="lnk" disabled={busy} onclick={reload}>{@render ico("reload")}{t("host.ts.reload")}</button>{/if}
    </div>
  {/if}

  {#if tab === "ts" && rows.length}
    <div class="list ts" role="listbox" aria-label={t("host.ts.list")}>
      {#each rows as r (r.ip)}
        {@const sel = peer?.ip === r.ip}
        <button role="option" aria-selected={sel} class:sel class:dim={!r.pick} disabled={!r.pick || busy} onclick={() => ((peer = r), (name = ""), resetState())}>
          <span class="rd">{@render ico(!r.pick ? "dash" : sel ? "radio" : "idle")}</span>
          {@render ico(r.linux ? "server" : "laptop")}
          <span class="who"><b>{r.name}</b><small>{!r.linux ? r.os : r.online ? "Linux" : since(r.seen) ? t("host.ts.lastSeen", { os: "Linux", when: since(r.seen) }) : "Linux"}</small></span>
          {#if !r.linux}<span class="st">{t("host.ts.unsupported")}</span>
          {:else}<span class="st" class:up={r.online}><i></i>{t(r.online ? "host.ts.on" : "host.ts.off")}</span>{/if}
        </button>
      {/each}
    </div>
    <div class="line">
      <label for="ts-user">{t("host.ts.user")}</label>
      <input id="ts-user" class="usr" bind:value={tsUser} disabled={busy} oninput={resetState} placeholder="user" spellcheck="false" autocapitalize="off" />
      <span class="hint" class:bad={!tsUserOk(tsUser.trim())}>{tsUserOk(tsUser.trim()) ? t("host.ts.keys") : t("host.ts.userBad")}</span>
    </div>
  {:else}
  <div class="find">
    {@render ico("search")}
    <!-- svelte-ignore a11y_autofocus -->
    <input disabled={installing} bind:value={name} oninput={resetState} placeholder={t("host.inputPh")} aria-label={t("host.inputAria")} spellcheck="false" autofocus />
  </div>

  {#if shown.length}
    <div class="list pick" role="listbox" aria-label={t("host.fromConfig")}>
      {#each shown as h (h.name)}
        <button role="option" aria-selected={h.name === trimmed} class:sel={h.name === trimmed} disabled={busy} onclick={() => ((name = h.name), resetState(), void runCheck())}>
          {@render ico("server")}<b>{h.name}</b><span>{sshTarget(h)}{h.via ? `, ${t("host.via", { host: h.via })}` : ""}</span>
          {#if h.name === trimmed}{@render ico("check")}{/if}
        </button>
      {/each}
    </div>
  {/if}
  <label class="line">{t("host.label")}<input bind:value={label} maxlength="40" placeholder={trimmed} spellcheck="false" /></label>
  {/if}

  {#if tab === "ssh" || !rows.length || ran}
  <ul class="list steps">
    {#each view.steps as s (s.id)}
      {@const ask = s.id === "gembala" && view.card === "install"}
      <li class={ask ? "warn" : s.state}>
        <div class="step">
          {@render ico(ask ? "download" : s.state)}
          <span class="lbl">{stepLabel(s)}</span>
          <span class="det" title={s.detail}>{stepDetail(s)}</span>
        </div>
        {#if CARD_STEP[view.card] === s.id}{@render card()}{/if}
      </li>
    {/each}
  </ul>
  {/if}

  {#if view.card === "paired"}<p class="note">{@render ico("info")}{t("host.card.paired", { host: trimmed })}</p>{/if}

  <div class="foot">
    {#if tab === "ts" && rows.length && !ran}
      <span class="note"></span>
      <button class="mini" onclick={onClose}>{t("common.cancel")}</button>
      <button class="mini go" disabled={!peer || !tsUserOk(tsUser.trim())} onclick={tsConnect}>{t("host.ts.connect", { host: peer?.name ?? "" })}</button>
    {:else}
    <p class="note">{@render ico("key")}{t("host.keys")}</p>
    <button class="mini" onclick={onClose}>{t("common.cancel")}</button>
    {#if view.canAdd || checking || pairing}
      <button class="mini go" disabled={!view.canAdd} onclick={finish}>{t("host.add")}</button>
    {:else if view.card !== "install" || check?.install !== "" || copied}
      <button class="mini go" disabled={!valid || busy} onclick={runCheck}>{t(view.canRetry ? "host.checkAgain" : "host.check")}</button>
    {/if}
    {/if}
  </div>
</div>

<style>
  .veil {
    position: absolute;
    inset: 0;
    z-index: 7;
    background: rgba(0, 0, 0, 0.35);
  }
  .mono {
    font: 12px "SF Mono", Menlo, monospace;
  }
  .box p {
    margin: 0;
  }
  .box .sub {
    color: var(--muted);
  }
  .box .err {
    color: var(--tx-red);
  }
  .box.bad {
    border-color: var(--tx-red);
  }
  .box pre {
    margin: 0;
    padding: 6px 8px;
    max-height: 120px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--card);
    color: var(--muted);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .cmdrow {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--card);
  }
  .cmdrow code {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    color: var(--fg);
  }
  .box-acts {
    gap: 8px;
    flex-wrap: wrap;
    display: flex;
    justify-content: flex-start;
  }
  .mini:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .card {
    position: absolute;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    z-index: 8;
    width: min(620px, 92%);
    max-height: calc(100% - 48px);
    overflow: auto;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 22px 24px;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .i {
    flex: none;
    width: 15px;
    height: 15px;
  }
  .head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }
  .head strong {
    font-size: 19px;
    font-weight: 600;
  }
  .head p {
    margin: 4px 0 0;
    color: var(--muted);
  }
  .x {
    display: flex;
    padding: 6px;
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--bg);
    color: var(--muted);
    cursor: pointer;
  }
  .find {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: none;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--bg);
    color: var(--muted);
  }
  .find:focus-within,
  .line input:focus {
    border-color: var(--accent);
  }
  input {
    flex: 1;
    min-width: 0;
    box-sizing: border-box;
    padding: 9px 0;
    border: 0;
    outline: none;
    background: none;
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .line input {
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--bg);
  }
  .list {
    flex: none;
    margin: 0;
    padding: 0;
    list-style: none;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--bg);
  }
  .list > * + * {
    border-top: 1px solid var(--line);
  }
  .pick {
    max-height: 154px;
    margin-top: -8px;
    overflow: auto;
  }
  .pick button {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    box-sizing: border-box;
    padding: 10px 12px;
    border-width: 0;
    background: none;
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .pick b {
    font-weight: 500;
  }
  .pick span {
    flex: 1;
    min-width: 0;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .pick .i {
    color: var(--muted);
  }
  .pick button.sel {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
  }
  .pick .sel .i {
    color: var(--tx-blue);
  }
  .tabs {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .seg {
    display: flex;
    gap: 2px;
    padding: 3px;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--bg);
  }
  .seg button {
    padding: 6px 12px;
    border: 0;
    border-radius: 7px;
    background: none;
    color: var(--muted);
    font: 500 13px system-ui, -apple-system, sans-serif;
    cursor: pointer;
  }
  .seg button.on {
    background: var(--fg);
    color: var(--bg);
  }
  .lnk {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
  }
  .ts button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    box-sizing: border-box;
    padding: 10px 14px;
    border-width: 0;
    background: none;
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .ts button.sel {
    background: color-mix(in srgb, var(--fg) 6%, transparent);
  }
  .ts button.dim {
    cursor: default;
  }
  .ts .rd,
  .ts .i {
    display: flex;
    color: var(--muted);
  }
  .ts .sel .rd {
    color: var(--fg);
  }
  .who {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: 2px;
  }
  .who b {
    font-weight: 600;
  }
  .who small,
  .st {
    color: var(--muted);
    font-size: 12.5px;
  }
  .st {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .st i {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--muted);
  }
  .st.up {
    color: var(--tx-green);
  }
  .st.up i {
    background: var(--tx-green);
  }
  .usr {
    flex: none;
    width: 180px;
  }
  .hint {
    flex: 1;
    color: var(--muted);
    text-align: right;
  }
  .hint.bad {
    color: var(--tx-red);
  }
  .steps li {
    padding: 10px 14px;
  }
  .step {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .step .lbl {
    flex: 1;
    min-width: 0;
  }
  .step .det {
    max-width: 240px;
    overflow: hidden;
    color: var(--muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .steps li.idle {
    color: var(--muted);
  }
  .ok .step .i {
    color: var(--tx-green);
  }
  .fail .step .i,
  .fail .det {
    color: var(--tx-red);
  }
  .warn .step .i,
  .warn .det {
    color: var(--tx-amber);
  }
  .busy .step .i,
  .busy .det {
    color: var(--tx-blue);
  }
  .i.spin {
    animation: spin 1.2s steps(8) infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .i.spin {
      animation: none;
    }
  }
  .box {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 10px;
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: 9px;
    line-height: 1.45;
  }
  .box.warn {
    border-color: color-mix(in srgb, var(--tx-amber) 55%, transparent);
    background: color-mix(in srgb, var(--tx-amber) 12%, transparent);
  }
  .box .why,
  .note {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }
  .why .i,
  .note .i {
    margin-top: 2px;
    color: var(--muted);
  }
  .note {
    flex: 1;
    margin: 0;
    color: var(--muted);
    line-height: 1.45;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .mini {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 7px 13px;
    border: 1px solid var(--btn-line);
    border-radius: 8px;
    background: var(--btn);
    color: var(--fg);
    font: 500 13px system-ui, -apple-system, sans-serif;
    cursor: pointer;
    white-space: nowrap;
  }
  .mini.go {
    border-color: transparent;
    background: var(--accent);
    color: #fff;
  }
  .mini.amber {
    border-color: transparent;
    background: #fbbf24;
    color: #1c1400;
  }
  .mini:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
