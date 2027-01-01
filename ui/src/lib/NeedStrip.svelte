<script lang="ts">
  // FR-44/FR-65/FR-99 P2, look from FR-119 (pen 54): the longest wait on top with one button, the rest as single lines.
  import AgentBox from "./AgentBox.svelte";
  import { word, type NeedRow } from "./attention";
  import Icon, { type IconName } from "./Icon.svelte";
  import { t, tOr } from "./i18n/state.svelte";
  import type { Key } from "./i18n";

  let { rows, simple, nextKey, titleOf, whoOf, iconOf, dotOf, paramsOf, subOf, ageOf, onneed, onsend, compact = false }: {
    rows: NeedRow[];
    simple: boolean;
    nextKey: string;
    titleOf: (row: NeedRow) => string;
    whoOf: (row: NeedRow) => string;
    iconOf: (row: NeedRow) => string;
    dotOf: (kind: NeedRow["kind"]) => string;
    paramsOf: (row: NeedRow) => Record<string, string>;
    subOf: (row: NeedRow) => string;
    ageOf: (at: number) => string;
    onneed: (row: NeedRow) => void;
    onsend: (row: NeedRow) => void;
    compact?: boolean; // FR-129 Ringkas (pen 197): the longest wait as one line, the count is in the head
  } = $props();

  const ICON: Partial<Record<NeedRow["kind"], IconName>> = { answer: "message", password: "terminal", message: "send", open: "send", reply: "send", stuck: "send", held: "send", gate: "plan", ship: "plan" };
  const first = $derived(rows[0]);
  const ask = (r: NeedRow) => dotOf(r.kind) === "approve";
  const what = (r: NeedRow) => t(r.what as Key, paramsOf(r));
  const line = (r: NeedRow) => [whoOf(r), what(r)].filter(Boolean).join(" ");
  const actText = (r: NeedRow) => (r.group === 1 ? t("need.openAnswer") : tOr(`need.act.${r.kind === "stuck" ? "enter" : r.act}`, ""));
  const tip = (r: NeedRow) => [`${titleOf(r)} · ${t(word(r.kind) as Key)}`, line(r), subOf(r)].filter(Boolean).join("\n");
</script>

{#if first && compact}
  <div class="need one" role="region" aria-label={t("side.needsYou")}>
    <button class="line" title={tip(first)} onclick={() => (first.act === "send" ? onsend(first) : onneed(first))}>
      <span class="ico"><Icon name="hand" size={13} /></span><span class="txt">{titleOf(first)}</span><b class="pill">{first.act === "send" ? actText(first) : t("need.answerBtn")}</b>
    </button>
  </div>
{:else if first}
  <div class="need" role="region" aria-label={t("side.needsYou")}>
    <button class="first" title={tip(first)} onclick={() => onneed(first)}>
      <AgentBox agent={iconOf(first)} icon={ICON[first.kind] ?? "terminal"} dot={ask(first) ? "approve" : "blocked"} big />
      <span class="main"><b>{titleOf(first)}</b><small>{line(first)}</small></span>
      <span class="age" class:ask={ask(first)}>{ageOf(first.at)}</span>
    </button>
    <button class="go" onclick={() => (first.act === "send" ? onsend(first) : onneed(first))}><b>{actText(first)}</b>{#if !simple && first.pane !== null && first.act !== "send"}<span>{nextKey}</span>{/if}</button>
    {#each rows.slice(1) as r (r.key)}
      <div class="row" class:ask={ask(r)}>
        <button class="line" title={tip(r)} onclick={() => onneed(r)}>
          <span class="ico"><Icon name={ICON[r.kind] ?? "hand"} size={13} /></span>
          <span class="txt">{titleOf(r)} <small>{what(r)}</small></span>
          <span class="age">{ageOf(r.at)}</span>
        </button>
        {#if r.act === "send"}<button class="act" onclick={() => onsend(r)}>{actText(r)}</button>{/if}
      </div>
    {/each}
  </div>
{/if}

<style>
  /* FR-129 Ringkas */
  .need.one {
    padding: 4px;
  }
  .need.one .line {
    gap: 6px;
  }
  .pill {
    flex: none;
    padding: 2px 8px;
    border-radius: 5px;
    background: var(--dot-amber);
    color: #1a1a1a;
    font-size: 11px;
  }
  .need {
    --row: var(--need-bg);
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 8px;
    margin: 4px 0 6px;
    padding: 10px;
    border-radius: 8px;
    background: var(--need-bg);
    font-size: 12px;
  }
  button {
    border: 0;
    background: none;
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .first,
  .line {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    padding: 0;
  }
  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .main > *,
  .txt {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  b {
    font-weight: 600;
  }
  small {
    color: var(--muted);
    font-size: 11px;
  }
  .age {
    flex: none;
    color: var(--muted);
    font-size: 11px;
    white-space: nowrap;
  }
  .first .age {
    color: var(--tx-amber);
  }
  .first .age.ask {
    color: var(--tx-purple);
  }
  .go {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    height: 26px;
    border-radius: 6px;
    background: var(--need-btn);
    color: var(--need-fg);
    white-space: nowrap;
  }
  .go span {
    font-size: 11px;
  }
  .go:hover {
    filter: brightness(1.06);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 18px;
  }
  .line {
    flex: 1;
  }
  .ico {
    display: grid;
    place-items: center;
    flex: none;
    width: 24px;
    color: var(--tx-amber);
  }
  .ask .ico {
    color: var(--tx-purple);
  }
  .txt {
    flex: 1;
    min-width: 0;
  }
  .line:hover .txt,
  .first:hover b {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .act {
    flex: none;
    padding: 1px 6px;
    border: 1px solid var(--line);
    border-radius: 4px;
    font-size: 11px;
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
</style>
