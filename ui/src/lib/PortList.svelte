<script lang="ts">
  // FR-134 (pen 324): every port the panes' processes listen on, opened from a port chip.
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import { t } from "./i18n/state.svelte";
  import type { Port } from "./load";

  let { rows, pane, at, whereOf, remote, oncopy, onbrowse, onpane, onstop, onclose }: {
    rows: Port[];
    pane: number; // the pane whose chip was clicked: its rows come first
    at: { left: number; bottom: number };
    whereOf: (pane: number) => string; // "title, workspace", with the machine's name for a host
    remote: (pane: number) => boolean; // a host's `localhost` is not this Mac's
    oncopy: (url: string) => void;
    onbrowse: (url: string) => void;
    onpane: (pane: number) => void;
    onstop: (row: Port) => void;
    onclose: () => void;
  } = $props();

  let card = $state<HTMLElement>();
  let asking = $state(""); // row whose stop button was clicked once
  const key = (r: Port) => `${r.pane} ${r.pid} ${r.port}`;
  const url = (r: Port) => `http://localhost:${r.port}`;
  const list = $derived([...rows].sort((a, b) => Number(b.pane === pane) - Number(a.pane === pane) || a.port - b.port));
  onMount(() => {
    const away = (e: PointerEvent) => { if (!(e.target as Element).closest(".ports, .portchip")) onclose(); };
    // on the document: the button that had focus is gone once its row is
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") (e.preventDefault(), e.stopPropagation(), onclose()); };
    document.addEventListener("pointerdown", away);
    document.addEventListener("keydown", esc, true);
    card?.focus();
    return () => (document.removeEventListener("pointerdown", away), document.removeEventListener("keydown", esc, true));
  });
</script>

<div class="ports" bind:this={card} role="dialog" tabindex="-1" aria-label={t("port.title")}
  style:left="max(8px, min({at.left}px, calc(100vw - 432px)))" style:top="max(8px, min({at.bottom + 6}px, calc(100vh - {Math.min(list.length, 6) * 58 + 56}px)))">
  <div class="head"><b>{t("port.title")}</b><span>{list.length}</span><span class="all">{t("port.all")}</span></div>
  <div class="rows">
    {#each list as r (key(r))}
      <div class="row" class:here={r.pane === pane}>
        <code>{r.port}</code>
        <div class="who">
          <span class="line"><b>{r.name}</b><button class="where" title={t("port.go")} onclick={() => onpane(r.pane)}>{whereOf(r.pane)}</button></span>
          {#if r.open}<small>{t("port.open")}</small>{/if}
        </div>
        {#if asking === key(r)}
          <button onclick={() => (asking = "")}>{t("common.cancel")}</button>
          <button class="danger" onclick={() => ((asking = ""), onstop(r))}>{t("port.stop")}</button>
        {:else}
          <!-- a host's localhost is not an address on this Mac: only the number is worth copying there -->
          {@const far = remote(r.pane)}
          <button class="ico" title={t(far ? "port.copyNum" : "port.copy")} aria-label={t(far ? "port.copyNumOf" : "port.copyOf", { port: r.port })} onclick={() => oncopy(far ? String(r.port) : url(r))}><Icon name="copy" size={14} /></button>
          <button class="ico" title={t("port.stopTip", { name: r.name })} aria-label={t("port.stopOf", { name: r.name, port: r.port })} onclick={() => (asking = key(r))}><Icon name="stop" size={14} /></button>
          {#if !far}<button class:pri={r.pane === pane} aria-label={t("port.browseOf", { port: r.port })} onclick={() => onbrowse(url(r))}>{t("port.browse")}</button>{/if}
        {/if}
      </div>
    {:else}
      <p>{t("port.none")}</p>
    {/each}
  </div>
</div>

<style>
  .ports {
    position: fixed;
    z-index: 8;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    width: 424px;
    max-width: calc(100vw - 16px);
    max-height: 404px;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--card);
    color: var(--fg);
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.4);
    font: 13px system-ui, -apple-system, sans-serif;
    outline: none;
  }
  .head {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    height: 42px;
    padding: 0 14px;
    color: var(--muted);
  }
  .head b {
    color: var(--fg);
  }
  .all {
    margin-left: auto;
    font-size: 12px;
  }
  b {
    font-weight: 600;
  }
  .rows {
    overflow-y: auto;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 11px 14px;
    border-top: 1px solid var(--line);
  }
  .row.here {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
  }
  code {
    flex: none;
    width: 48px;
    font: 14px ui-monospace, Menlo, monospace;
  }
  .who {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  .line {
    display: flex;
    align-items: baseline;
    gap: 7px;
    min-width: 0;
  }
  small {
    color: var(--tx-amber);
    font-size: 12px;
  }
  p {
    margin: 0;
    padding: 12px 14px;
    border-top: 1px solid var(--line);
    color: var(--muted);
  }
  button {
    flex: none;
    height: 30px;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--field);
    color: var(--fg);
    font: inherit;
    cursor: pointer;
  }
  button.pri {
    border-color: transparent;
    background: #2563eb;
    color: #fff;
    font-weight: 600;
  }
  button.danger {
    color: var(--tx-red);
  }
  button.ico {
    display: grid;
    place-items: center;
    width: 28px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
  }
  button.ico:hover {
    background: var(--line);
    color: var(--fg);
  }
  button.where {
    flex: 0 1 auto;
    height: auto;
    min-width: 0;
    padding: 0;
    overflow: hidden;
    border: 0;
    background: none;
    color: var(--muted);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  button.where:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
</style>
