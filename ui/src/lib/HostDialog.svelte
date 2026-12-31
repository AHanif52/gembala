<script lang="ts">
  // FR-114 / SEC-44: Add SSH host dialog (mockups 43 + 44).
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { evaluateHostFlow, hostNameOk, installCmd, LINGER_CMD, sshTarget, type HostCheck, type SshHost } from "./hosts";
  import { errText, t } from "./i18n/state.svelte";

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
  onMount(async () => (names = ((await invoke<SshHost[]>("host_names").catch(() => [])) ?? []).filter((h) => !known.includes(h.name))));

  let name = $state("");
  let checking = $state(false);
  let pairing = $state(false);
  let check = $state<HostCheck | null>(null);
  let checkError = $state("");
  let pairStatus = $state<"paired" | "pending" | null>(null);
  let pairError = $state("");
  let copied = $state("");
  let runSeq = 0;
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
    pairError = "";
    copied = "";
    installErr = "";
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
    check = res;

    // Evaluate check before pairing: missing binary or older version stops here.
    const afterCheck = evaluateHostFlow({ name: target, appVer, check: res });
    if (afterCheck.card === "install" || afterCheck.card === "outdated") return;

    pairing = true;
    try {
      const status = await invoke<string>("host_pair", { name: target, bin: afterCheck.bin });
      if (seq !== runSeq) return;
      pairStatus = status === "pending" ? "pending" : "paired";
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

  function stepLabel(id: "ssh" | "gembala" | "linger" | "pair"): string {
    const h = trimmed || "host";
    if (id === "ssh") return t("host.step.ssh");
    if (id === "gembala") return t("host.step.gembala", { host: h });
    if (id === "linger") return t("host.step.linger");
    return t("host.step.pair", { host: h });
  }

  const glyph = (st: string) => (st === "ok" ? "✓" : st === "fail" ? "✕" : st === "warn" ? "!" : st === "busy" ? "◌" : "○");

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      onClose();
    } else if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      if ((e.target as HTMLElement).tagName === "BUTTON") return void (e.target as HTMLElement).click();
      if (view.canAdd) finish();
      else runCheck();
    }
  }
</script>

<div class="veil" role="presentation" onpointerdown={onClose}></div>
<div class="card" role="dialog" aria-modal="true" aria-label={t("host.title")} tabindex="-1" onkeydown={onKey}>
  <div class="head"><strong>{t("host.title")}</strong></div>
  <p class="hint">{t("host.sub")}</p>

  <div class="line">
    <!-- svelte-ignore a11y_autofocus -->
    <input
      class="grow mono"
      disabled={installing}
      bind:value={name}
      oninput={resetState}
      placeholder={t("host.inputPh")}
      aria-label={t("host.inputAria")}
      spellcheck="false"
      autofocus
    />
    <button class="mini" disabled={!valid || busy} onclick={runCheck}>
      {view.canRetry ? t("host.checkAgain") : t("host.check")}
    </button>
  </div>

  {#if shown.length}
    <div class="pick" role="listbox" aria-label={t("host.fromConfig")}>
      {#each shown as h (h.name)}
        <button role="option" aria-selected={h.name === trimmed} class:sel={h.name === trimmed} disabled={busy} onclick={() => ((name = h.name), resetState(), void runCheck())}>
          <b>{h.name}</b><span>{sshTarget(h)}{h.via ? `, ${t("host.via", { host: h.via })}` : ""}</span>
        </button>
      {/each}
    </div>
  {/if}
  <label class="line">{t("host.label")}<input class="grow" bind:value={label} maxlength="40" placeholder={trimmed} spellcheck="false" /></label>

  <ul class="steps">
    {#each view.steps as s (s.id)}
      <li class={s.state}>
        <span class="ico">{glyph(s.state)}</span>
        <span class="lbl">{stepLabel(s.id)}</span>
        <span class="det mono">{s.detail || (s.state === "idle" ? "—" : "")}</span>
      </li>
    {/each}
  </ul>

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
        <p>{t("host.card.what", { ver: appVer, arch: check.arch ?? "" })}</p>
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
          <button class="mini go" disabled={installing} onclick={install}>{installing ? t("host.installing") : t("host.install")}</button>
          <button class="mini" onclick={() => copyCmd(installCmd(trimmed, appVer))}>{copied === installCmd(trimmed, appVer) ? t("common.copied") : t("host.installSelf")}</button>
        </div>
      {:else if check?.install && view.os !== "Darwin"}
        <p class="sub">{errText(check.install)}</p>
      {/if}
      {#if installErr}<p class="err" role="alert">{errText(installErr)}</p>{/if}
      <p class="sub">{t("host.card.installNote")}</p>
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
    <div class="box warn">
      <p>{t("host.card.pending")}</p>
    </div>
  {:else if view.card === "pair_error"}
    <div class="box bad">
      <p>{t("host.card.pairErr", { err: errText(view.detail) })}</p>
    </div>
  {:else if view.card === "paired"}
    <div class="box info">
      <p>{t("host.card.paired", { host: trimmed })}</p>
    </div>
  {/if}

  <div class="acts">
    <button class="mini" onclick={onClose}>{t("common.cancel")} <span class="k">Esc</span></button>
    {#if view.canAdd}
      <button class="mini go" onclick={finish}>{t("host.add")} <span class="k">Enter</span></button>
    {:else}
      <button class="mini go" disabled={!valid || busy} onclick={runCheck}>
        {view.canRetry ? t("host.checkAgain") : t("host.check")} <span class="k">Enter</span>
      </button>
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
  .card {
    position: absolute;
    left: 50%;
    top: 48px;
    transform: translateX(-50%);
    z-index: 8;
    width: min(520px, 92%);
    max-height: calc(100% - 96px);
    overflow: auto;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 16px 18px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .head {
    font-size: 14px;
  }
  .hint {
    margin: 0;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.45;
  }
  .line {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  input {
    box-sizing: border-box;
    padding: 6px 8px;
    border: 1px solid var(--line);
    border-radius: 5px;
    background: var(--bg);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .mono {
    font: 12px "SF Mono", Menlo, monospace;
  }
  .steps {
    list-style: none;
    margin: 2px 0;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .steps li {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
  }
  .steps li.idle {
    color: var(--muted);
  }
  .steps .ico {
    width: 14px;
    text-align: center;
    flex: none;
  }
  .steps li.ok .ico {
    color: var(--tx-green, #16a34a);
  }
  .steps li.fail .ico,
  .steps li.fail .lbl {
    color: var(--tx-red, #dc2626);
  }
  .steps li.warn .ico {
    color: var(--tx-amber, #d97706);
  }
  .steps li.busy .ico {
    color: var(--accent, #3b82f6);
  }
  .steps .lbl {
    flex: 1;
    min-width: 0;
  }
  .steps .det {
    color: var(--muted);
    max-width: 210px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .box {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    font-size: 12px;
    line-height: 1.45;
  }
  .box p {
    margin: 0;
  }
  .box .sub {
    color: var(--muted);
  }
  .box .err {
    color: var(--tx-red, #dc2626);
  }
  .box.bad {
    border-color: var(--tx-red, #dc2626);
  }
  .box.warn {
    border-color: var(--tx-amber, #d97706);
  }
  .box.info {
    color: var(--muted);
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
  .pick {
    display: flex;
    flex-direction: column;
    flex: none;
    max-height: 172px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 6px;
  }
  .pick button {
    display: flex;
    gap: 10px;
    flex: none;
    padding: 8px 10px;
    border: 0;
    background: none;
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .pick button + button {
    border-top: 1px solid var(--line);
  }
  .pick button.sel {
    background: color-mix(in srgb, var(--accent, #3b82f6) 16%, transparent);
  }
  .pick span {
    min-width: 0;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .box-acts {
    gap: 8px;
    flex-wrap: wrap;
    display: flex;
    justify-content: flex-start;
  }
  .acts {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .mini {
    padding: 4px 10px;
    border: 1px solid var(--line);
    border-radius: 5px;
    background: var(--bg);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
    cursor: pointer;
    white-space: nowrap;
  }
  .mini:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .mini.go {
    border-color: var(--accent, #3b82f6);
  }
  .k {
    margin-left: 4px;
    color: var(--muted);
    font-size: 11px;
  }
</style>
