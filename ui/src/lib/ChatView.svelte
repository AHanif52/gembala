<script lang="ts">
  // FR-121/FR-122 (TECH 76.3): Gembala Chat's right side for the selected agent. A structured pane's conversation
  // (stage b1/b2: Oh My Pi, Command Code, Antigravity CLI) comes in as `conv`; other agents say where they open
  import type { Snippet } from "svelte";
  import { t, tOr } from "./i18n/state.svelte";

  let {
    pane,
    info,
    title = "",
    gone = false,
    note = "",
    onterminal,
    onchanges,
    conv,
  }: {
    pane: number;
    info?: { name: string; agent: string; status?: string };
    /// the sidebar's label for this agent (tab title or its task), else the pane name
    title?: string;
    gone?: boolean;
    note?: string;
    onterminal: (pane: number) => void;
    /// TECH 76.3 stage d (pen 127): the changes panel with this agent's turns and "Balikin" (FR-70)
    onchanges?: (pane: number) => void;
    /// the conversation of a structured pane, rendered for `pane`
    conv?: Snippet<[number]>;
  } = $props();

  const name = $derived(info?.name ?? "");
  const status = $derived(gone ? "" : (info?.status ?? ""));
</script>

<div class="chat">
  <header>
    <b>{title || name}</b>{#if title && title !== name}<span class="nm">{name}</span>{/if}
    {#if status}<span class="st {status}">{tOr(`status.${status}`, status)}</span>{/if}
    {#if conv && onchanges && !gone}<button class="mini chg" onclick={() => onchanges(pane)}>{t("chat.changes")}</button>{/if}
  </header>
  {#if conv}
    <!-- "Buka tampilan terminal" while Terminal can't be opened says so here too, not only on the card -->
    {#if note}<p class="note top" role="status">{note}</p>{/if}
    <div class="conv">{@render conv(pane)}</div>
  {:else}
  <div class="body">
    <div class="card">
      <b>{t("chat.inTerminal", { name })}</b>
      <p>{gone ? t("chat.gone") : t("chat.notYet")}</p>
      <div class="acts"><button class="mini pri" onclick={() => onterminal(pane)}>{t("chat.openTerminal")}</button></div>
      {#if note}<p class="note" role="status">{note}</p>{/if}
    </div>
  </div>
  {/if}
</div>

<style>
  .chg {
    margin-left: auto;
    padding: 4px 10px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: none;
    color: inherit;
    font: inherit;
  }
  .chat {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 44px;
    padding: 0 16px;
    border-bottom: 1px solid var(--line);
    flex: none;
  }
  .st,
  .nm {
    color: var(--muted);
  }
  .st.working {
    color: var(--accent);
  }
  .st.blocked {
    color: var(--tx-amber);
  }
  .st.done {
    color: var(--tx-green);
  }
  .conv {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .body {
    flex: 1;
    display: grid;
    place-items: center;
    padding: 24px;
  }
  .card {
    width: min(440px, 100%);
    padding: 18px 20px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--card);
  }
  .card p {
    margin: 6px 0 0;
    color: var(--muted);
    line-height: 1.45;
  }
  .acts {
    display: flex;
    justify-content: flex-end;
    margin-top: 14px;
  }
  .note {
    font-size: 12px;
  }
  .note.top {
    flex: none;
    margin: 0;
    padding: 6px 16px;
    border-bottom: 1px solid var(--line);
    color: var(--tx-amber);
  }
  /* same as the page's main button (FR-119 Saran) */
  .mini.pri {
    padding: 4px 10px;
    border: 1px solid var(--pri-line);
    border-radius: 8px;
    background: var(--pri-line);
    color: #fff;
    font: inherit;
  }
  .mini.pri:hover {
    background: color-mix(in srgb, var(--pri-line) 88%, #fff);
  }
</style>
