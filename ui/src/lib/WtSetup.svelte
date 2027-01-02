<script lang="ts">
  // FR-133 (pen 323): the steps of a worktree being made ready, above its terminal where the command's output appears.
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import { i18n, t } from "./i18n/state.svelte";
  import type { WtRun } from "./worktree";

  let { run, agent, onretry, onskip, oncancel, onremove, onkeep }: {
    run: WtRun;
    agent: string;
    onretry: () => void;
    onskip: () => void;
    oncancel: () => void;
    onremove: () => void;
    onkeep: () => void;
  } = $props();

  let now = $state(Date.now());
  onMount(() => {
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });
  const sec = (ms: number, digits = 1) => t("wts.sec", { n: (Math.max(0, ms) / 1000).toLocaleString(i18n.lang, { maximumFractionDigits: digits }) });
  const copied = $derived(run.copy.length - run.kept.length);
  const failed = $derived(run.state === "failed");
</script>

<div class="wts" role="status">
  <div class="top"><b>{t(run.state === "canceled" ? "wts.canceled" : failed ? "wts.failed" : "wts.title")}</b>
    <small>{run.state === "canceled" ? t("wts.left", { dir: run.dir }) : failed ? t("wts.notStarted", { agent }) : t("wts.sub", { agent })}</small></div>
  {#if run.state !== "canceled"}
    <ol>
      <li><i class="ok"><Icon name="check" size={12} /></i><span>{t("wts.made")}</span><small>{run.branch}</small><time>{sec(run.addMs)}</time></li>
      {#if run.copyFailed}
        <li class="bad"><i><Icon name="x" size={12} /></i><span>{t("wts.copyFailed", { path: run.copyFailed.path })}</span><small>{t(run.copyFailed.code === "copy_outside" ? "wts.outside" : "wts.unreadable")}</small></li>
      {:else if run.copy.length}
        <li><i class="ok"><Icon name="check" size={12} /></i><span>{t("wts.copied", { n: copied })}</span><small title={run.copy.join(", ")}>{run.copy.join(", ")}{run.kept.length ? ` · ${t("wts.kept", { n: run.kept.length })}` : ""}</small>{#if run.copyMs >= 50}<time>{sec(run.copyMs)}</time>{/if}</li>
      {/if}
      {#if run.cmd}
        <li class:bad={run.code !== undefined} class:wait={!!run.copyFailed}>
          <i class:spin={run.state === "run"}><Icon name={run.code !== undefined ? "x" : run.copyFailed ? "timer" : "refresh"} size={12} /></i><code title={run.cmd}>{run.cmd}</code>
          <small></small><time>{run.code !== undefined ? t("wts.code", { code: run.code }) : run.copyFailed ? t("wts.waiting") : sec(now - run.at, 0)}</time></li>
      {/if}
      <li class="wait"><i><Icon name="timer" size={12} /></i><span>{t("wts.start", { agent })}</span><small></small><time>{t("wts.waiting")}</time></li>
    </ol>
  {/if}
  <div class="acts">
    {#if run.state === "canceled"}
      <button onclick={onremove}>{t("wts.remove")}</button><button onclick={onkeep}>{t("wts.leave")}</button>
    {:else}
      {#if failed && !run.copyFailed}<button class="pri" onclick={onretry}>{t("wts.retry")}</button>{/if}
      <button disabled={run.state === "stopping"} onclick={onskip}>{t(failed ? "wts.without" : "wts.skip")}</button>
      <button disabled={run.state === "stopping"} onclick={oncancel}>{t("wts.cancel")}</button>
    {/if}
  </div>
</div>

<style>
  .wts {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border-bottom: 1px solid var(--line);
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .top {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  b {
    font-weight: 600;
  }
  small,
  time {
    color: var(--muted);
    font-size: 12px;
  }
  ol {
    margin: 0;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 8px;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 34px;
    padding: 0 12px;
  }
  li + li {
    border-top: 1px solid var(--line);
  }
  li small {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  code {
    min-width: 0;
    overflow: hidden;
    font: 12px "SF Mono", Menlo, monospace;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  i {
    flex: none;
    color: var(--tx-blue);
  }
  i.ok {
    color: var(--tx-green);
  }
  li.wait,
  li.wait i {
    color: var(--muted);
  }
  li.bad i,
  li.bad time {
    color: var(--tx-red);
  }
  i.spin {
    animation: turn 1.2s steps(8) infinite;
  }
  @keyframes turn {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    i.spin {
      animation: none;
    }
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  button {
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
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
</style>
