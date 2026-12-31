<script lang="ts">
  // FR-119 item 3 (pen 56): what a machine is busy with, per workspace and pane. Nothing closes without a click on that pane.
  import { onMount } from "svelte";
  import { panes as panesOf } from "./layout";
  import Icon from "./Icon.svelte";
  import { i18n, t, tn } from "./i18n/state.svelte";
  import { gb, gbWhole, others, sum, type Load, type Use } from "./load";
  import { GLYPH, type Tab, type Ws } from "./sidebar";

  let { name, load, trail, own, wss, left, agentOf, idle, title, codeOf, onopen, onpane, onclosepane }: {
    name: string;
    load: Load;
    trail: { cpu: number; ram: number }[]; // the last 2 minutes, oldest first
    own: Use; // Gembala on this machine: the daemon, and the app on this Mac
    wss: Ws[]; // of this machine
    left: number;
    agentOf: (pane: number) => string;
    idle: (pane: number) => boolean;
    title: (t: Tab) => string;
    codeOf: (pane: number) => string;
    onopen: (open: boolean) => void;
    onpane: (pane: number) => void;
    onclosepane: (pane: number) => void;
  } = $props();

  let picking = $state(false); // "Pick what to close": every idle agent gets its own close button
  let card = $state<HTMLElement>();
  const use = (p: number): Use => load.panes[p] ?? { cpu: null, rss: 0 };
  type Row = { pane: number; name: string; note: string; depth: number; use: Use };
  const groups = $derived(
    wss.map((w) => {
      const rows: Row[] = [];
      const add = (tb: Tab, depth: number) => {
        const ps = panesOf(tb.tree);
        for (const p of ps) rows.push({ pane: p, name: ps.length > 1 && p !== tb.focus ? codeOf(p) : title(tb), note: idle(p) ? t("side.idle") : codeOf(p), depth, use: use(p) });
        for (const kid of w.tabs.filter((x) => x.parent === tb.id)) add(kid, depth + 1);
      };
      for (const tb of w.tabs.filter((x) => !x.parent)) add(tb, 1);
      const live = rows.filter((r) => load.panes[r.pane]);
      return { w, rows: live, use: sum(live.map((r) => r.use)) };
    }).filter((g) => g.rows.length).sort((a, b) => (b.use.cpu ?? 0) - (a.use.cpu ?? 0) || b.use.rss - a.use.rss),
  );
  const rest = $derived(others(load, [own, ...groups.map((g) => g.use)]));
  const quiet = $derived(groups.flatMap((g) => g.rows).filter((r) => agentOf(r.pane) && idle(r.pane)));
  const pc = (n: number | null) => (n === null ? "" : `${Math.round(n)}%`);
  onMount(() => {
    const away = (e: PointerEvent) => { if (!(e.target as Element).closest(".loadcard, .hload, .veil, .modal, [role=dialog], [role=alertdialog]")) onopen(false); };
    document.addEventListener("pointerdown", away);
    card?.focus();
    return () => document.removeEventListener("pointerdown", away);
  });
</script>

{#snippet meter(u: Use)}<span class="meter" aria-hidden="true"><i style:width="{u.cpu ?? 0}%"></i></span>{/snippet}
{#snippet nums(u: Use)}<span class="cpu" class:hot={(u.cpu ?? 0) >= 20}>{pc(u.cpu)}</span><span class="ram">{gb(u.rss, i18n.lang)}</span>{/snippet}

<div class="loadcard" bind:this={card} role="dialog" tabindex="-1" aria-label={t("load.title", { name })} style:left="{left}px" onkeydown={(e) => e.key === "Escape" && (e.stopPropagation(), onopen(false))}>
  <div class="head"><b>{t("load.title", { name })}</b><small>{t("load.range")}</small></div>
  <div class="two">
    <div class="big"><span><b>{pc(load.cpu) || "…"}</b> <small>CPU</small></span>
      <div class="graph" aria-hidden="true">{#each trail as s, i (i)}<i style:height="{Math.max(4, s.cpu)}%"></i>{/each}</div></div>
    <div class="big"><span><b>{gb(load.used, i18n.lang)}</b> <small>{t("load.of", { total: gbWhole(load.total) })}</small></span>
      <div class="graph" aria-hidden="true">{#each trail as s, i (i)}<i style:height="{Math.max(4, s.ram)}%"></i>{/each}</div></div>
  </div>
  <div class="rows">
    {#each groups as g (g.w.id)}
      <div class="row top"><i class="sw {g.w.color ?? ''}" aria-hidden="true"></i><b>{g.w.name}</b><span class="note"></span>{@render meter(g.use)}{@render nums(g.use)}</div>
      {#each g.rows as r (r.pane)}
        <div class="row" style:padding-left="{r.depth * 16}px">
          <span class="mark {agentOf(r.pane)}">{#if GLYPH[agentOf(r.pane)]}{GLYPH[agentOf(r.pane)]}{:else}<Icon name="terminal" size={11} />{/if}</span>
          <button class="who" onclick={() => onpane(r.pane)}>{r.name}</button><span class="note">{r.note}</span>
          {#if picking && agentOf(r.pane) && idle(r.pane)}<button class="shut" onclick={() => onclosepane(r.pane)}>{t("load.close")}</button>{/if}
          {@render nums(r.use)}
        </div>
      {/each}
    {/each}
    <div class="row top"><b>Gembala</b><span class="note">{t(own.rss > load.daemon.rss ? "load.app" : "load.daemon")}</span>{@render meter(own)}{@render nums(own)}</div>
    <div class="row top"><b>{t("load.others")}</b><span class="note"></span>{@render meter(rest)}{@render nums(rest)}</div>
  </div>
  {#if quiet.length}
    <div class="save"><span>{tn("load.idle", quiet.length, { size: gb(sum(quiet.map((r) => r.use)).rss, i18n.lang) })}</span>
      <button onclick={() => (picking = !picking)}>{t(picking ? "load.done" : "load.pick")}</button></div>
  {/if}
</div>

<style>
  .loadcard {
    position: fixed;
    top: 60px;
    z-index: 8;
    display: flex;
    flex-direction: column;
    gap: 12px;
    box-sizing: border-box;
    width: 400px;
    max-width: calc(100vw - 16px);
    max-height: calc(100vh - 80px);
    padding: 16px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--card);
    color: var(--fg);
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.4);
    font: 12px system-ui, -apple-system, sans-serif;
    outline: none;
  }
  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    font-size: 13px;
  }
  b {
    font-weight: 600;
  }
  small,
  .note,
  .ram,
  .cpu {
    color: var(--muted);
    font-size: 11px;
  }
  .two {
    display: flex;
    gap: 16px;
  }
  .big {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 6px;
  }
  .big b {
    font-size: 18px;
    font-variant-numeric: tabular-nums;
  }
  .graph {
    display: flex;
    align-items: flex-end;
    justify-content: flex-end;
    gap: 2px;
    height: 28px;
  }
  .graph i {
    flex: 1;
    max-width: 8px;
    border-radius: 1px;
    background: var(--muted);
  }
  .rows {
    overflow-y: auto;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 24px;
    white-space: nowrap;
  }
  .row.top {
    height: 28px;
  }
  .row > b,
  .who {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .note {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sw {
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 2px;
    background: var(--dot-idle);
  }
  .sw.red { background: #ef4444; }
  .sw.orange { background: #f97316; }
  .sw.yellow { background: #eab308; }
  .sw.green { background: #22c55e; }
  .sw.blue { background: #3b82f6; }
  .sw.purple { background: #a855f7; }
  .sw.pink { background: #ec4899; }
  .sw.cyan { background: #06b6d4; }
  .sw.brown { background: #a16207; }
  .mark {
    display: grid;
    place-items: center;
    flex: none;
    width: 14px;
    color: var(--muted);
    font-size: 11px;
  }
  .mark.claude { color: var(--tx-claude); }
  .mark.omp { color: var(--tx-purple); }
  .mark.codex { color: var(--tx-codex); }
  .mark.opencode { color: var(--tx-blue); }
  .mark.commandcode { color: var(--tx-commandcode); }
  .mark.gemini { color: var(--tx-gemini); }
  .mark.agy { color: var(--tx-agy); }
  .meter {
    flex: none;
    width: 56px;
    height: 4px;
    overflow: hidden;
    border-radius: 2px;
    background: var(--rail);
  }
  .meter i {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: var(--muted);
  }
  .cpu {
    flex: none;
    width: 30px;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .cpu.hot {
    color: var(--fg);
    font-weight: 600;
  }
  .ram {
    flex: none;
    width: 48px;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  button {
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .who {
    min-width: 0;
    padding: 0;
  }
  .who:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .shut {
    flex: none;
    padding: 1px 7px;
    border: 1px solid var(--line);
    border-radius: 4px;
    font-size: 11px;
  }
  .shut:hover {
    background: var(--line);
  }
  .save {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 8px 8px 12px;
    border-radius: 8px;
    background: var(--field);
  }
  .save button {
    height: 26px;
    padding: 0 10px;
    border-radius: 6px;
    background: var(--fg);
    color: var(--card);
    font-weight: 600;
    white-space: nowrap;
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
</style>
