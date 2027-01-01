<script lang="ts">
  // FR-121/FR-122 (TECH 76.3 stage a): Gembala Chat's right side for the selected agent. The conversation itself comes
  // in stage b (b1 Oh My Pi, b1c Claude Code from hooks); until then every agent says where it can be opened
  import { t, tOr } from "./i18n/state.svelte";

  let {
    pane,
    info,
    title = "",
    gone = false,
    note = "",
    onterminal,
  }: {
    pane: number;
    info?: { name: string; agent: string; status?: string };
    /// the sidebar's label for this agent (tab title or its task), else the pane name
    title?: string;
    gone?: boolean;
    note?: string;
    onterminal: (pane: number) => void;
  } = $props();

  const name = $derived(info?.name ?? "");
  const status = $derived(gone ? "" : (info?.status ?? ""));
</script>

<div class="chat">
  <header>
    <b>{title || name}</b>{#if title && title !== name}<span class="nm">{name}</span>{/if}
    {#if status}<span class="st {status}">{tOr(`status.${status}`, status)}</span>{/if}
  </header>
  <div class="body">
    <div class="card">
      <b>{t("chat.inTerminal", { name })}</b>
      <p>{gone ? t("chat.gone") : t("chat.notYet")}</p>
      <div class="acts"><button class="mini pri" onclick={() => onterminal(pane)}>{t("chat.openTerminal")}</button></div>
      {#if note}<p class="note" role="status">{note}</p>{/if}
    </div>
  </div>
</div>

<style>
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
