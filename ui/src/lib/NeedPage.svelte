<script lang="ts">
  // FR-128 pen 190 (TECH 77.3): the Notifikasi page, two tabs. "Nunggu lu" = FR-119 pen 110: everything waiting for the
  // user, grouped the way the strip orders it (attention.ts): 1 the agent stopped, 2 a message waits for approval, 3 a run
  // waits at a gate; same rows and actions as NeedStrip. "Riwayat" = the daemon's history (notes.list), replacing the
  // old bell panel.
  import AgentBox from "./AgentBox.svelte";
  import type { NeedRow } from "./attention";
  import { noteGroups, type NoteRow } from "./notice";
  import { loc, t, tOr } from "./i18n/state.svelte";
  import type { Key } from "./i18n";

  let { tab, rows, notes, left, nextKey, titleOf, whoOf, iconOf, dotOf, paramsOf, ageOf, noteTitle, noteWho, noteText, onneed, onsend, onnote, onseeall, ontab, onclose }: {
    tab: "need" | "history";
    notes: NoteRow[];
    noteTitle: (n: NoteRow) => string;
    noteWho: (n: NoteRow) => string;
    noteText: (n: NoteRow) => string;
    onnote: (n: NoteRow) => void;
    onseeall: () => void;
    ontab: (tab: "need" | "history") => void;
    rows: NeedRow[];
    left: number;
    nextKey: string;
    titleOf: (row: NeedRow) => string;
    whoOf: (row: NeedRow) => string;
    iconOf: (row: NeedRow) => string;
    dotOf: (kind: NeedRow["kind"]) => string;
    paramsOf: (row: NeedRow) => Record<string, string>;
    ageOf: (at: number) => string;
    onneed: (row: NeedRow) => void;
    onsend: (row: NeedRow) => void;
    onclose: () => void;
  } = $props();

  const groups = $derived([1, 2, 3].map((g) => ({ g, rows: rows.filter((r) => r.group === g) })).filter((x) => x.rows.length));
  const actText = (r: NeedRow) => (r.group === 1 ? t("need.answerBtn") : tOr(`need.act.${r.kind === "stuck" ? "enter" : r.act}`, t("need.act.open")));
  const act = (r: NeedRow) => (r.act === "send" ? onsend(r) : (onclose(), onneed(r)));
  const unseen = $derived(notes.filter((n) => !n.seen).length);
  const history = $derived(noteGroups(notes, Date.now()));
  const hhmm = (s: number) => new Date(s * 1000).toLocaleTimeString(loc(), { hour: "2-digit", minute: "2-digit" });
  const DOT: Record<string, string> = { done: "done", failed: "stuck", approve: "approve" };
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && (e.preventDefault(), onclose())} />

<section class="needpage" style:left="{left}px" aria-label={t("bell.title")}>
  <header>
    <span><h2>{t("bell.title")}</h2><small>{t(tab === "need" ? "need.pageSub" : "notif.sub")}</small></span>
    <button class="x" onclick={onclose} aria-label={t("common.close")}>×</button>
  </header>
  <div class="bar">
    <span class="tabs" role="tablist">
      <button role="tab" aria-selected={tab === "need"} class:on={tab === "need"} onclick={() => ontab("need")}>{t("notif.tabNeed")} <b>{rows.length}</b></button>
      <button role="tab" aria-selected={tab === "history"} class:on={tab === "history"} onclick={() => ontab("history")}>{t("notif.tabHistory")} <b>{unseen}</b></button>
    </span>
    {#if tab === "need"}<span class="keys">{nextKey} <small>{t("need.nextWord")}</small></span>
    {:else if unseen}<button class="go" onclick={onseeall}>{t("bell.markAll")}</button>{/if}
  </div>
  {#if tab === "history"}
    {#each history as grp (grp.g)}
      <h3>{t(`notif.g.${grp.g}` as Key)}</h3>
      <div class="list">
        {#each grp.rows as n (n.id)}
          <button class="row txtrow" class:seen={n.seen} onclick={() => onnote(n)}>
            <AgentBox agent={n.agent} dot={n.seen ? "" : (DOT[n.kind] ?? "blocked")} />
            <span class="txt">
              <span><b>{noteTitle(n)}</b> <small>{noteWho(n)}</small></span>
              <small class:bad={n.kind === "failed"}>{noteText(n)}</small>
            </span>
            {#if !n.seen}<i class="new" aria-label={t("notif.new")}></i>{/if}
            <span class="age">{hhmm(n.at)}</span>
          </button>
        {/each}
      </div>
    {:else}
      <p class="empty">{t("bell.empty")}</p>
    {/each}
  {:else}
  {#each groups as grp (grp.g)}
    <h3>{t(`need.g${grp.g}` as Key)}</h3>
    <div class="list">
      {#each grp.rows as r (r.key)}
        <div class="row">
          <AgentBox agent={iconOf(r)} dot={dotOf(r.kind) === "approve" ? "approve" : "blocked"} />
          <button class="txt" onclick={() => (onclose(), onneed(r))}>
            <span><b>{titleOf(r)}</b> <small>{whoOf(r)}</small></span>
            <small>{t(r.what as Key, paramsOf(r))}</small>
          </button>
          <span class="age">{ageOf(r.at)}</span>
          <button class="go" class:need={r.group === 1} onclick={() => act(r)}>{actText(r)}</button>
        </div>
      {/each}
    </div>
  {:else}
    <p class="empty">{t("notif.noNeed")}</p>
  {/each}
  {/if}
</section>

<style>
  .needpage {
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 6;
    overflow: auto;
    padding: 28px max(24px, calc((100% - 1040px) / 2));
    background: var(--bg);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  header {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    margin-bottom: 8px;
  }
  header > span:first-child {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 4px;
  }
  h2 {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
  }
  header small,
  .txt small,
  .age {
    color: var(--muted);
  }
  .keys {
    font-size: 12px;
  }
  .x {
    border: 0;
    background: none;
    color: var(--muted);
    font-size: 18px;
    cursor: pointer;
  }
  h3 {
    margin: 22px 0 8px;
    font-size: 13px;
    font-weight: 600;
  }
  .list {
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--card);
    overflow: hidden;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
  }
  .row + .row {
    border-top: 1px solid var(--line);
  }
  .txt {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: 3px;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .age {
    font-size: 12px;
    white-space: nowrap;
  }
  .go {
    padding: 5px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    font-size: 12px;
    white-space: nowrap;
    cursor: pointer;
  }
  .bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-top: 18px;
  }
  .tabs {
    display: inline-flex;
    padding: 2px;
    border: 1px solid var(--line);
    border-radius: 8px;
  }
  .tabs button {
    padding: 4px 12px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
  }
  .tabs button b {
    margin-left: 4px;
    font-weight: 500;
  }
  .tabs button.on {
    background: var(--fg);
    color: var(--bg);
  }
  .txtrow {
    width: 100%;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .txtrow:hover {
    background: color-mix(in srgb, var(--line) 45%, transparent);
  }
  .txtrow.seen b {
    color: var(--muted);
  }
  .bad {
    color: var(--tx-red) !important;
  }
  .new {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--tx-blue);
  }
  .empty {
    margin: 24px 0;
    color: var(--muted);
  }
  .go.need {
    border-color: var(--need-btn);
    background: var(--need-btn);
    color: var(--need-fg);
    font-weight: 600;
  }
</style>
