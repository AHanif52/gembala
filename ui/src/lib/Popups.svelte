<script lang="ts">
  // FR-128 pen 191/193 (TECH 77.3): pop ups beside the rail, answered in place. Yellow = waits on you and stays; done and
  // failed go after 5 s (History keeps them). Never takes focus: the page gives it back to the terminal after a click,
  // so Enter in a terminal never answers a pop up. Permission, question and password show the pane's own permission bar
  // (the same source and answer path, `pane.answer` with its seq).
  import type { Snippet } from "svelte";
  import AgentBox from "./AgentBox.svelte";
  import { KINDS, type Popup } from "./notice";
  import { t } from "./i18n/state.svelte";

  let { items, left, now, titleOf, agentOf, textOf, msgOf, ageOf, bar, onopen, onapprove, onreject, onchanges, onclose }: {
    items: Popup[];
    left: number;
    now: number;
    titleOf: (pane: number) => string;
    agentOf: (pane: number) => string;
    textOf: (p: Popup) => string;
    /// the message an approve pop up is about (FR-87), by id; none = an agent asking to open one: only "Buka pane"
    msgOf: (id?: string) => { from: string; preview: string } | null;
    ageOf: (at: number) => string;
    bar: Snippet<[number]>;
    onopen: (p: Popup) => void;
    onapprove: (p: Popup) => void;
    onreject: (p: Popup) => void;
    onchanges: (p: Popup) => void;
    onclose: (p: Popup) => void;
  } = $props();

  const DOT: Record<string, string> = { done: "done", failed: "stuck", approve: "approve" };
</script>

{#if items.length}
  <div class="pops" style:left="{left}px" role="region" aria-label={t("pop.region")}>
    {#each items as p (p.id)}
      {@const m = p.kind === "approve" ? msgOf(p.msg) : null}
      <div class="pop {p.kind}" class:wait={KINDS[p.kind].waits} role="status">
        <div class="top">
          <AgentBox agent={agentOf(p.pane)} dot={DOT[p.kind] ?? "blocked"} big />
          <span class="txt">
            <b>{titleOf(p.pane)}</b>
            <small>{m ? `"${m.preview}"` : textOf(p)}</small>
          </span>
          <span class="age">{ageOf(p.at)}</span>
        </div>
        {#if p.kind === "permission" || p.kind === "answer" || p.kind === "password"}
          <div class="body">{@render bar(p.pane)}</div>
        {/if}
        <div class="acts">
          {#if p.kind === "approve" && m}
            <button class="plain" onclick={() => onopen(p)}>{t("pop.editFirst")}</button>
            <span class="grow"></span>
            <button class="btn" onclick={() => onreject(p)}>{t("msg.reject")}</button>
            <button class="btn pri" onclick={() => onapprove(p)}>{t("pop.send")}</button>
          {:else if p.kind === "limit"}
            <span class="grow"></span>
            <button class="btn" onclick={() => onclose(p)}>{t("pop.wait")}</button>
          {:else if p.kind === "done"}
            <button class="plain" onclick={() => onclose(p)}>{t("common.close")}</button>
            <span class="grow"></span>
            <button class="btn" onclick={() => onchanges(p)}>{t("pop.changes")}</button>
            <button class="btn" onclick={() => onopen(p)}>{t("pop.open")}</button>
          {:else}
            <button class="plain" onclick={() => onopen(p)}>{t(p.kind === "password" ? "pop.openTerminal" : "pop.openPane")}</button>
            <span class="grow"></span>
            {#if !KINDS[p.kind].waits}<button class="btn" onclick={() => onclose(p)}>{t("common.close")}</button>{/if}
          {/if}
        </div>
      </div>
    {/each}
  </div>
{/if}

<style>
  .pops {
    position: fixed;
    top: 90px;
    z-index: 8;
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: 380px;
    max-width: calc(100vw - 80px);
    max-height: calc(100vh - 120px);
    overflow-y: auto;
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .pop {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--card);
    color: var(--fg);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
  }
  .pop.wait {
    border-color: color-mix(in srgb, var(--dot-amber) 45%, var(--line));
    background: color-mix(in srgb, var(--dot-amber) 7%, var(--card));
  }
  .pop.failed {
    border-color: color-mix(in srgb, var(--tx-red) 45%, var(--line));
  }
  .top {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }
  .txt {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: 2px;
  }
  .txt small {
    overflow: hidden;
    color: var(--muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .age {
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }
  .body :global(.pbar) {
    margin: 0;
  }
  .acts {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .grow {
    flex: 1;
  }
  .plain {
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
  }
  .plain:hover {
    color: var(--fg);
  }
  .btn {
    padding: 5px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .btn.pri {
    border-color: var(--need-btn);
    background: var(--need-btn);
    color: var(--need-fg);
    font-weight: 600;
  }
</style>
