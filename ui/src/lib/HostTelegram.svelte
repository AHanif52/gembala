<script lang="ts">
  // FR-125 (TECH 69.5): a machine's own Telegram bot, so its agents reach the phone with the Mac closed. One bot per
  // machine: Telegram lets only one program read a bot's messages. The token goes over ssh to that machine's daemon.
  import { invoke } from "@tauri-apps/api/core";
  import { call } from "./daemon";
  import { errText, i18n, t } from "./i18n/state.svelte";

  let { host, label, tg, macBot = "" }: { host: string; label: string; tg: any; macBot?: string } = $props();

  let token = $state("");
  let busy = $state(false);
  let err = $state("");
  let sure = $state(false);
  const linked = $derived(!!tg?.name && tg.state !== "off");
  const same = $derived(!!tg?.bot && tg.bot === macBot);
  $effect(() => {
    void tg;
    busy = false;
  });

  async function pair() {
    [err, busy] = ["", true];
    // the bot speaks this app's language; a server's own is rarely the user's
    await call("config.set", { section: "ui", key: "language", value: i18n.lang }, host).catch(() => {});
    const r = await call("telegram.pair", { token }, host).catch((e) => ({ error: String(e) }));
    if (r?.error) [err, busy] = [errText(r.error), false];
    else token = "";
  }
  async function unpair() {
    if (!sure) return void (sure = true);
    sure = false;
    await call("telegram.unpair", {}, host).catch(() => {});
  }
</script>

{#if linked}
  <div class="row">
    <span class="grow">{t("set.tg.on", { bot: tg.bot || "bot" })}<small>{tg.state === "on" ? t("set.tg.bound", { name: tg.name }) : errText(tg.error || "offline")}</small></span>
    <button class="mini danger" onclick={unpair}>{t(sure ? "set.tg.unpairSure" : "set.tg.unpair")}</button>
  </div>
{:else}
  <div class="row">
    <span class="grow">{t("set.hosttg.token", { host: label })}<small>{t("set.hosttg.tokenSub")}</small></span>
    <button class="mini" onclick={() => invoke("open_url", { url: "https://t.me/BotFather" })}>{t("set.tg.botfather")}</button>
    <input class="mono" type="password" bind:value={token} placeholder="8123456789:AA…" spellcheck="false" autocomplete="off" aria-label={t("set.tg.s2")} />
    <button class="mini pri" disabled={!token.trim() || busy} onclick={pair}>{t(busy ? "set.tg.checking" : "set.tg.check")}</button>
  </div>
  {#if tg?.state === "pairing"}
    <div class="row">
      {#if tg.link}
        <span class="grow">/start {tg.code}<small>{t("set.tg.waiting", { n: Math.ceil((tg.code_secs ?? 600) / 60) })}</small></span>
        <button class="mini" onclick={() => invoke("copy_text", { text: `/start ${tg.code}` })}>{t("set.tg.copy")}</button>
        <button class="mini pri" onclick={() => invoke("open_url", { url: tg.link })}>{t("set.tg.open")}</button>
      {:else}
        <span class="grow">{t("set.tg.expired")}</span>
      {/if}
    </div>
  {/if}
{/if}
{#if same}<div class="row"><span class="bad" role="alert">{t("set.hosttg.same", { bot: macBot })}</span></div>{/if}
{#if err || (!linked && tg?.error)}<div class="row"><span class="bad" role="alert">{err || errText(tg.error)}</span></div>{/if}

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    padding: 8px 12px;
  }
  .row + .row {
    border-top: 1px solid var(--line);
  }
  .grow {
    flex: 1;
    min-width: 200px;
  }
  small {
    display: block;
    color: var(--muted);
  }
  .bad {
    color: var(--tx-red, #dc2626);
  }
  input {
    width: 180px;
    padding: 4px 8px;
    border: 1px solid var(--line);
    border-radius: 5px;
    background: var(--bg);
    color: var(--fg);
    font: 12px "SF Mono", Menlo, monospace;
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
  .mini.pri {
    border-color: var(--accent, #3b82f6);
  }
  .mini.danger {
    color: var(--tx-red, #dc2626);
  }
</style>
