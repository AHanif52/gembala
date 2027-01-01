<script lang="ts">
  // FR-128 pen 194 (TECH 77.3): "Selama lu pergi", once when the person comes back after more than 15 minutes and
  // something happened. One lane per agent from the daemon's status log (awayLanes); labels come from the live pane.
  import AgentBox from "./AgentBox.svelte";
  import type { Lane } from "./notice";
  import { t } from "./i18n/state.svelte";

  let { lanes, since, now, titleOf, agentOf, clock, dur, live, onpane, onclose }: {
    lanes: Lane[];
    since: number;
    now: number;
    titleOf: (l: Lane) => string;
    agentOf: (l: Lane) => string;
    clock: (s: number) => string;
    dur: (s: number) => string;
    /// the lane's pane is still open (a closed one can't be jumped to)
    live: (l: Lane) => boolean;
    onpane: (l: Lane) => void;
    onclose: () => void;
  } = $props();

  // it opens by itself while the terminal has focus: take focus to the box (not a button, so Enter presses nothing),
  // keep Tab inside, and catch Esc before xterm, or it would reach the agent (cancel its work, reject a permission)
  let box = $state<HTMLDivElement>();
  $effect(() => box?.focus());
  function keys(e: KeyboardEvent) {
    if (e.key === "Escape") return void (e.preventDefault(), e.stopPropagation(), onclose());
    if (e.key !== "Tab" || !box) return;
    const all = [...box.querySelectorAll<HTMLElement>("button:not(:disabled)")];
    const i = all.indexOf(document.activeElement as HTMLElement);
    if (!box.contains(document.activeElement) || (e.shiftKey ? i <= 0 : i === all.length - 1)) {
      e.preventDefault();
      (e.shiftKey ? all.at(-1) : all[0])?.focus();
    }
  }
  const span = $derived(Math.max(1, now - since));
  const pct = (s: number) => `${(Math.min(Math.max(s, since), now) - since) / span * 100}%`;
  const DOT = { wait: "blocked", failed: "stuck", done: "done", work: "working" } as const;
  const first = $derived(lanes.find((l) => l.end.tone === "wait" && live(l)));
  const endText = (l: Lane) =>
    l.end.tone === "wait" ? t("away.waiting")
    : l.end.tone === "failed" ? t("away.failed", { time: clock(l.end.at) })
    : l.end.tone === "done" ? t("away.done", { time: clock(l.end.at) })
    : t("away.working");
</script>

<svelte:window onkeydowncapture={keys} />
<div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="box" role="dialog" aria-modal="true" aria-labelledby="away-h" tabindex="-1" bind:this={box}>
    <header>
      <span>
        <h2 id="away-h">{t("away.title")}</h2>
        <small>{t("away.sub", { dur: dur(now - since), time: clock(since) })}</small>
      </span>
      <button class="x" aria-label={t("common.close")} onclick={onclose}>✕</button>
    </header>
    <div class="lanes">
      {#each lanes as l (l.key)}
        <button class="lane" disabled={!live(l)} onclick={() => onpane(l)}>
          <AgentBox agent={agentOf(l)} dot={DOT[l.end.tone]} big />
          <b>{titleOf(l)}</b>
          <span class="track">
            {#each l.segs as g, i (i)}<span class="seg {g.tone}" style:left={pct(g.from)} style:width="max(6px, calc({pct(g.to)} - {pct(g.from)}))"></span>{/each}
          </span>
          <span class="end {l.end.tone}">{endText(l)}</span>
        </button>
      {/each}
      <div class="axis">
        <span style:left="0">{clock(since)}</span>
        <span style:left="50%">{clock(since + span / 2)}</span>
        <span style:left="100%">{clock(now)}</span>
      </div>
    </div>
    <footer>
      <small>{t("away.note")}</small>
      <span class="grow"></span>
      <button class="btn" onclick={onclose}>{t("common.close")}</button>
      {#if first}<button class="btn pri" onclick={() => onpane(first)}>{t("away.start")}</button>{/if}
    </footer>
  </div>
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 12;
    display: grid;
    place-items: center;
    background: rgba(0, 0, 0, 0.35);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .box {
    display: flex;
    flex-direction: column;
    gap: 18px;
    width: min(800px, calc(100vw - 80px));
    max-height: calc(100vh - 80px);
    padding: 22px 24px;
    overflow-y: auto;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--card);
    color: var(--fg);
    box-shadow: 0 16px 48px rgba(0, 0, 0, 0.45);
  }
  .box:focus {
    outline: none;
  }
  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
  }
  h2 {
    margin: 0 0 4px;
    font-size: 19px;
    font-weight: 600;
  }
  header small,
  footer small {
    color: var(--muted);
  }
  .x {
    width: 28px;
    height: 28px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--muted);
    cursor: pointer;
  }
  .lanes {
    border: 1px solid var(--line);
    border-radius: 8px;
    padding-bottom: 14px;
  }
  .lane {
    display: grid;
    grid-template-columns: 28px 120px 1fr 130px;
    align-items: center;
    gap: 14px;
    width: 100%;
    padding: 12px 14px;
    border: 0;
    border-bottom: 1px solid var(--line);
    background: none;
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .lane:disabled {
    cursor: default;
  }
  .lane:not(:disabled):hover {
    background: color-mix(in srgb, var(--fg) 4%, transparent);
  }
  .lane b {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .track {
    position: relative;
    height: 8px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--fg) 10%, transparent);
  }
  .seg {
    position: absolute;
    top: 0;
    height: 100%;
    border-radius: 4px;
  }
  .work {
    --c: var(--tx-blue);
  }
  .done {
    --c: var(--tx-green);
  }
  .failed {
    --c: var(--tx-red);
  }
  .wait {
    --c: var(--dot-amber);
  }
  .seg {
    background: var(--c);
  }
  .end {
    color: var(--c);
    text-align: right;
    white-space: nowrap;
  }
  .axis {
    position: relative;
    height: 14px;
    margin: 12px calc(130px + 28px) 0 calc(28px + 120px + 42px);
    color: var(--muted);
    font-size: 11px;
  }
  .axis span {
    position: absolute;
    transform: translateX(-50%);
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .grow {
    flex: 1;
  }
  .btn {
    padding: 6px 14px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    cursor: pointer;
  }
  .btn.pri {
    border-color: var(--need-btn);
    background: var(--need-btn);
    color: var(--need-fg);
    font-weight: 600;
  }
</style>
