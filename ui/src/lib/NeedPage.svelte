<script lang="ts">
  // FR-119 pen 110: everything waiting for the user on one page, grouped the way the strip orders it (attention.ts):
  // 1 the agent stopped, 2 a message waits for approval, 3 a run waits at a gate. Same rows and actions as NeedStrip.
  import AgentBox from "./AgentBox.svelte";
  import type { NeedRow } from "./attention";
  import { t, tOr } from "./i18n/state.svelte";
  import type { Key } from "./i18n";

  let { rows, left, nextKey, titleOf, whoOf, iconOf, dotOf, paramsOf, ageOf, onneed, onsend, onclose }: {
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
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && (e.preventDefault(), onclose())} />

<section class="needpage" style:left="{left}px" aria-label={t("need.pageTitle", { n: rows.length })}>
  <header>
    <span><h2>{t("need.pageTitle", { n: rows.length })}</h2><small>{t("need.pageSub")}</small></span>
    <span class="keys">{nextKey} <small>{t("need.nextWord")}</small></span>
    <button class="x" onclick={onclose} aria-label={t("common.close")}>×</button>
  </header>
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
  {/each}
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
  .go.need {
    border-color: var(--need-btn);
    background: var(--need-btn);
    color: var(--need-fg);
    font-weight: 600;
  }
</style>
