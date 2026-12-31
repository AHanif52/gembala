<script lang="ts">
  // FR-119 (TECH 70.3): the sidebar. State and actions stay with the page; they arrive as props and in `fn`.
  import { invoke } from "@tauri-apps/api/core";
  import type { Snippet } from "svelte";
  import NeedStrip from "$lib/NeedStrip.svelte";
  import type { NeedRow } from "$lib/attention";
  import { live as runLive, type Snap } from "$lib/harness";
  import { loc, t as tt, tn as ttn, tOr } from "$lib/i18n/state.svelte";
  import { combo, isMac } from "$lib/keys.svelte";
  import { panes } from "$lib/layout";
  import type { RTab } from "$lib/recipe-builder";
  import type { Host, HostState } from "$lib/remote";
  import { AGENTS, GLYPH, type Tab, type Ws } from "$lib/sidebar";
  import { crossLink, needsUser, ownerDot, relRows } from "$lib/subtabs";
  import { noteLines, upgradeCmd, type Upd } from "$lib/update";

  let {
    wss = $bindable(), editing = $bindable(), updOpen = $bindable(),
    at, meta, hosts, hostGroups, hostState, hostTry, runs, needList, order, rtabs, showKey, previews, showPreview, dragging,
    latestHelper, helperTip, asking, mdPane, simple, full, now, upd, updNew, appVer, width, icon, fn,
  }: {
    wss: Ws[];
    editing: { kind: "tab" | "ws" | "pane"; id: string; value: string } | null;
    updOpen: boolean;
    at: { ws: number; tab: number };
    meta: Record<number, any>;
    hosts: Host[];
    hostGroups: { key: string; name: string }[];
    hostState: Record<string, HostState>;
    hostTry: Record<string, { n: number; at: number; why: string }>;
    runs: Record<string, Snap>;
    needList: NeedRow[];
    order: { wi: number; ti: number; t: Tab }[];
    rtabs: RTab[];
    showKey: string | null;
    previews: Record<number, string>;
    showPreview: boolean;
    dragging: { kind: "tab" | "ws"; wi: number; ti: number; over: { wi: number; ti: number }; line: { top: number; left: number; width: number } } | null;
    latestHelper: { id: string; parent: string } | null;
    helperTip: boolean;
    asking: boolean; // a question or picker is open: no hint cards
    mdPane: number | null; // pane whose Markdown panel has unsaved text
    simple: boolean;
    full: boolean;
    now: number;
    upd: Upd | null;
    updNew: boolean;
    appVer: string;
    width: number;
    icon: Snippet<[string]>;
    fn: Record<string, (...a: any[]) => any>; // the page's own functions; they never change
  } = $props();

  // svelte-ignore state_referenced_locally
  const {
    acctOf, addHostWorkspace, addWorkspace, agentLabel, agentOf, ago, asDot, closeRecipe, closeTabs, connectHost, copy, dismissHelperTip,
    dotOf, dragSide, goNeed, hasGridOf, helperDot, helperRows, helperStatus, home, hostLine, hostName, jumpTo, needCountIn, needIcon,
    needSub, needTitle, newTab, newTask, openPalette, openTab, paneAgent, profileMenu, relInfo, relLink, rowParams, saveEdit, sendNow,
    showRecipe, skipUpdate, splitOf, startDrag, startHelperDrag, stat, stText, tabMenu, tabStatus, title, toggleFlow, where, worst, wsMenu, wsPane,
  } = fn;
  const ws = $derived(wss[at.ws]);
</script>

{#snippet linkChip(l: { from: string; to: string; host: boolean } | null)}
  <!-- FR-116 item 5: runs elsewhere. The row it sits on is the button that goes there -->
  {#if l}
    {@const kind = (name: string) => (!l.host ? "folder" : name === tt("host.thisMac") ? "laptop" : "server")}
    {@const label = tt("rel.link", { from: l.from, to: l.to })}
    <span class="rlink" role="img" title={label} aria-label={label}>{@render icon(kind(l.from))}{@render icon("right")}{@render icon(kind(l.to))}</span>
  {/if}
{/snippet}

<!-- FR-98: the `.full` padding also applies with a native frame (Linux), where there are no macOS window buttons -->
<aside class="side" aria-label={tt("menu.tab")} style:width="{width}px" style:left="44px" class:dragging={!!dragging} class:full={full || !isMac}>
  <!-- transparent title bar: window button area + window drag -->
  <div class="drag" data-tauri-drag-region></div>
  <button class="add find" onclick={openPalette}>
    <span class="fl"><svg class="pfind" viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="4.4" fill="none" stroke="currentColor" stroke-width="1.4" /><path d="M10.4 10.4 14 14" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" /></svg>{tt("side.find")}</span>
    <span class="n">{combo("tab.search")}</span>
  </button>
  <!-- FR-99 P1: the main door, framed and named after what happens (not a "New task" label that reads like a to-do) -->
  <button class="add ask" onclick={newTask}><span>+ {tt("hn.newTask")}</span><span class="n">{combo("task.new")}</span></button>
  {#if ws && runs[ws.id] && runs[ws.id].state !== "gate"}
    <button class="add" onclick={toggleFlow}>
      {runLive(runs[ws.id]) ? "● " : ""}{runs[ws.id].name} · {tOr(`hn.state.${runs[ws.id].state}`, runs[ws.id].state)}
    </button>
  {/if}
  <!-- FR-44/FR-65/FR-99 P2: the wait strip has its own component; the pane and flow actions stay with the page. -->
  <NeedStrip rows={needList} {simple} nextKey={combo("pane.attention.next")} titleOf={needTitle} iconOf={needIcon} dotOf={dotOf}
    paramsOf={rowParams} subOf={needSub} ageOf={(at) => ago(now - at)} onneed={goNeed} onsend={sendNow} />
  {#each hosts.length ? hostGroups : [{ key: "", name: "" }] as g (g.key)}
  {#if hosts.length}
    <!-- FR-114: host = top level of the sidebar (mockup 42); click a cut host = try now -->
    <div class="hostg" class:cut={!!g.key && hostState[g.key] !== "ok"}>
      <span class="hico" aria-hidden="true">{g.key ? "▤" : "▭"}</span>
      <span class="hname" title={g.key}>{g.name}</span>
      {#if g.key}
        {@const st = hostState[g.key]}
        <button class="hst {st ?? 'lost'}" title={hostTry[g.key]?.why || g.key}
          onclick={() => st !== "ok" && st !== "connecting" && connectHost(hosts.find((h) => h.name === g.key)!)}>{hostLine(g.key)}</button>
        <button class="hadd" title={tt("host.addWs")} aria-label={tt("host.addWs")} disabled={st !== "ok"} onclick={() => addHostWorkspace(g.key)}>+</button>
      {/if}
    </div>
  {/if}
  {#each wss as w, wi (w.id)}
  {#if (w.host ?? "") === g.key}
    <!-- FR-44: click the title = expand/collapse; rename through right click or the palette -->
    {@const liftWs = dragging?.kind === "ws" && dragging.wi === wi}
    <!-- FR-44: colored workspace block (mockup-warna-tab variant D) -->
    <div class="wsg {w.color ?? ''}">
    <div class="ws" data-wi={wi} data-k="{w.id}:h" class:lift={liftWs} class:target={dragging?.kind === "tab" && dragging.over.wi === wi && dragging.wi !== wi}
      role="button" tabindex="0" aria-expanded={!w.collapsed} title={w.root}
      onclick={() => editing?.id !== w.id && (w.collapsed = !w.collapsed)}
      onkeydown={(e) => e.key === "Enter" && e.target === e.currentTarget && (w.collapsed = !w.collapsed)}
      onpointerdown={(e) => startDrag(e, "ws", wi)} oncontextmenu={(e) => wsMenu(e, wi)}>
      {#if editing?.kind === "ws" && editing.id === w.id}
        <!-- svelte-ignore a11y_autofocus -->
        <input class="edit" bind:value={editing.value} onkeydown={(e) => e.key === "Enter" && saveEdit()} onblur={saveEdit} autofocus aria-label={tt("side.wsName")} />
      {:else}
        <span class="chev" aria-hidden="true">{w.collapsed ? "▸" : "▾"}</span>
        <span class="wsname" title={w.name}>{w.name}</span>
        {#if w.collapsed}
          <!-- FR-44: collapsed still shows the tab count and the most severe status; FR-99 P2: while something waits, the
               count of what waits takes that place (a collapsed row has no room for both, mockup section 1) -->
          {@const st = worst(w.tabs.flatMap((t) => panes(t.tree)))}
          {@const need = needCountIn(wi)}
          <span class="wsum">{#if need}{"· "}<span class="needsum">{tt("need.inWs", { n: need })}</span>{:else}{#if stText(st)}<span class="dot {st}" aria-hidden="true"></span><span class="st {st}">{stText(st)}</span>{" · "}{/if}{ttn("side.tabs", w.tabs.length)}{/if}</span>
        {:else}
          {@const g = meta[wsPane(w) ?? 0]?.git}
          {#if g?.repo && g.branch}
            <span class="wsgit" title={tt("ws.git", { branch: g.branch, files: g.files ?? 0, ahead: g.ahead ?? 0, behind: g.behind ?? 0 })}><span class="br">{g.branch}</span>{#if g.files}<span class="ch">{g.files}</span>{/if}{#if g.ahead}<span class="up">↑{g.ahead}</span>{/if}{#if g.behind}<span class="down">↓{g.behind}</span>{/if}</span>
          {/if}
        {/if}
        <!-- FR-52: new tab in THIS workspace; right click/Option = pick a profile -->
        <button class="wsadd" title={tt("side.newTabTip", { name: w.name })} aria-label={tt("side.newTabAria", { name: w.name })}
          onpointerdown={(e) => e.stopPropagation()}
          onclick={(e) => (e.stopPropagation(), e.altKey ? profileMenu(e, wi) : newTab(undefined, wi))}
          oncontextmenu={(e) => profileMenu(e, wi)}>+</button>
      {/if}
    </div>
    {#if !w.collapsed && !w.tabs.length}
      <button class="add empty-ws" data-wi={wi} data-k="{w.id}:e" class:lift={liftWs}
        onclick={() => newTab(undefined, wi)}>+ Tab</button>
    {/if}
    {#each w.collapsed ? [] : helperRows(w) as row (`${row.kind}:${row.tab.id}:${row.pane ?? ""}`)}
      {@const t = row.tab as Tab}
      {@const ti = w.tabs.indexOf(t)}
      {#if row.kind === "rel"}
        <!-- FR-116 (TECH 65): the rail, one line for everything an agent started -->
        <div class="rel" class:under={row.pane !== undefined}>
          {#each relRows((row.children ?? []) as Tab[], row.subagents ?? 0, relInfo) as r (r.kind === "rel" ? r.tab.id : r.kind)}
            {#if r.kind === "relHead"}
              <div class="relh">{tt("rel.head", { n: r.count })}{#if r.needs}{" "}<span class="needsum">{tt(simple ? "rel.needsSimple" : "rel.needs", { n: r.needs })}</span>{/if}</div>
            {:else if r.kind === "relOther"}
              <div class="relh">{tt("rel.other")}</div>
              <div class="relsub">{@render icon("bot")}{ttn("rel.subagents", r.subagents)}</div>
            {:else}
              {@const c = r.tab}
              {@const p = c.focus}
              {@const st = stat(p)}
              {@const ag = paneAgent(p)}
              {@const name = !simple && meta[p]?.name && meta[p].name !== title(c) ? `${meta[p].name} · ${title(c)}` : title(c)}
              <button class="tab relrow" class:on={at.ws === wi && ws?.tabs[at.tab]?.id === c.id && !showKey} data-wi={wi} data-ti={w.tabs.indexOf(c)} data-k={c.id}
                title={`${name} · ${helperStatus(p)}\n${tt("helper.shortcut", { next: combo("tab.helper.next"), prev: combo("tab.helper.prev") })}`}
                onpointerdown={(e) => startHelperDrag(e, w, wi, c)} oncontextmenu={(e) => tabMenu(e, wi, c)} onclick={() => openTab(wi, c)}
                ondblclick={() => (editing = { kind: "tab", id: c.id, value: c.title || title(c) })}>
                {#if editing?.kind === "tab" && editing.id === c.id}
                  <!-- svelte-ignore a11y_autofocus -->
                  <input class="edit" bind:value={editing.value} onkeydown={(e) => e.key === "Enter" && saveEdit()} onblur={saveEdit} autofocus aria-label={tt("side.tabName")} />
                {:else}
                  <span class="dot {r.dot}" aria-hidden="true"></span>{#if ag}<span class="aico {ag}">{GLYPH[ag]}</span>{/if}<span class="cname">{name}</span>
                  {#if mdPane !== null && panes(c.tree).includes(mdPane)}<span class="md-dot">● md</span>{/if}
                  {@render linkChip(relLink(w, row.pane ?? t.focus, p))}
                  <span class="cst st {st}">{r.word}{#if r.age}<span class="age">{" "}{r.age}</span>{/if}</span>
                  <span class="x" role="button" tabindex="-1" aria-label={tt("side.closeTab", { name: title(c) })}
                    onclick={(e) => (e.stopPropagation(), closeTabs(wi, [c]))} onkeydown={(e) => e.key === "Enter" && closeTabs(wi, [c])}>×</span>
                {/if}
              </button>
            {/if}
          {/each}
        </div>
      {:else if row.kind === "pane"}
        <!-- FR-101 item 1 (TECH 29): a tab split by hand lists its agents as rows under the title; its helpers hang in a rail under the pane that opened them -->
        {@const p = row.pane!}
        {@const ps = stat(p)}
        {@const pa = paneAgent(p)}
        {@const pdot = ownerDot(asDot(ps), w.tabs.filter((x) => x.parent === t.id && x.opener === p).map(helperDot))}
        <button class="tab helper" class:blocked={ps === "blocked"} class:approve={ps === "approve"} class:on={at.ws === wi && at.tab === ti && t.focus === p} onclick={() => jumpTo(p)}>
          <span class="tt"><span class="dot {pdot}" aria-hidden="true"></span>{#if pa}<span class="aico {pa}" title={pa}>{GLYPH[pa]}</span>{/if}{meta[p]?.name}{pa ? ` · ${agentLabel(p)}` : meta[p]?.busy ? ` · ${meta[p].busy}` : ""}</span>
          <span class="sub"><span class="st {ps}">{!pa && meta[p]?.busy && ps !== "blocked" ? tt("helper.workingFor", { time: ago(now - (meta[p].since ?? now)) }) : helperStatus(p)}</span>{ps === "blocked" || ps === "approve" ? ` · ${tt("helper.open")}` : ""}{acctOf(p) ? ` · ${acctOf(p)}` : ""}</span>
          {#if showPreview && previews[p] && ps !== "blocked"}<span class="sub">{previews[p]}</span>{/if}
        </button>
      {:else if row.kind === "fold"}
        <button class="helper-fold" aria-expanded={!!t.shellsOpen} onclick={() => (t.shellsOpen = !t.shellsOpen)}>{t.shellsOpen ? "▾" : "▸"} {tt("split.shells", { n: row.count ?? 0 })}</button>
      {:else}
      {@const n = order.findIndex((o) => o.t === t)}
      {@const agents = panes(t.tree).map((p) => meta[p]?.busy).filter(Boolean)}
      {@const st = tabStatus(t)}
      <!-- FR-116 item 4: a helper that needs the user colors its owner's dot, also while the rail is folded -->
      {@const dot = ownerDot(asDot(st), w.tabs.filter((x) => x.parent === t.id).map(helperDot))}
      <!-- FR-101 item 1 (TECH 29): a tab split by hand lists its agents as rows below the title, like helpers -->
      {@const sp = splitOf(t)}
      <button class="tab {t.color ?? ''}" class:on={at.ws === wi && at.tab === ti && !showKey} class:blocked={st === "blocked"} class:approve={st === "approve"} data-wi={wi} data-ti={ti}
        class:lift={(dragging?.kind === "tab" && dragging.wi === wi && dragging.ti === ti) || (dragging?.kind === "ws" && dragging.wi === wi)}
        data-k={t.id} onpointerdown={(e) => startDrag(e, "tab", wi, ti)} oncontextmenu={(e) => tabMenu(e, wi, t)}
        onclick={() => openTab(wi, t)}
        ondblclick={() => (editing = { kind: "tab", id: t.id, value: t.title || title(t) })}>
        {#if editing?.kind === "tab" && editing.id === t.id}
          <!-- svelte-ignore a11y_autofocus -->
          <input class="edit" bind:value={editing.value} onkeydown={(e) => e.key === "Enter" && saveEdit()} onblur={saveEdit} autofocus aria-label={tt("side.tabName")} />
        {:else}
          {@const ag = panes(t.tree).map(agentOf).find(Boolean) ?? ""}
          {#if sp}<span class="tt">{#if needsUser(dot)}<span class="dot {dot}" aria-hidden="true"></span>{/if}{title(t)}</span>{:else}
          <span class="tt">{#if ag || stText(st) || dot !== "idle"}<span class="dot {dot}" aria-hidden="true"></span>{/if}{#if ag}<span class="aico {ag}" title={ag}>{GLYPH[ag]}</span>{/if}{#if hasGridOf(t)}<span class="gico" title={tt("grid.tabTip")}>▦</span>{/if}<span class="cname">{ag && !simple && meta[t.focus]?.name && meta[t.focus].name !== title(t) ? `${meta[t.focus].name} · ` : ""}{title(t)}</span>{#if mdPane !== null && panes(t.tree).includes(mdPane)}<span class="md-dot">● md</span>{/if}</span>{/if}
          <span class="n" class:haschip={!!row.count}>{@render linkChip(crossLink({ ws: w.name, host: w.host ?? tt("host.thisMac") }, { ws: w.name, host: hostName(t.focus) }))}<span class="k">{n >= 0 && n < 9 ? combo(`tab.goto.${n + 1}`) : ""}</span>{#if row.count}
            {@const toggle = (e: Event) => (e.preventDefault(), e.stopPropagation(), (t.helpersOpen = !row.open))}
            <span class="relchip" role="button" tabindex="0" aria-expanded={!!row.open} aria-label={tt("rel.toggle", { n: row.count })} title={tt("rel.toggle", { n: row.count })}
              onpointerdown={(e) => e.stopPropagation()} ondblclick={(e) => e.stopPropagation()} onclick={toggle} onkeydown={(e) => (e.key === "Enter" || e.key === " ") && toggle(e)}>{row.count}<i aria-hidden="true">{row.open ? "▾" : "▸"}</i></span>{/if}<span class="x" role="button" tabindex="-1" aria-label={tt("side.closeTab", { name: title(t) })}
              onclick={(e) => (e.stopPropagation(), closeTabs(wi, [t]))} onkeydown={(e) => e.key === "Enter" && closeTabs(wi, [t])}>×</span></span>
          {@const g = meta[t.focus]?.git}
          <!-- FR-61: accounts other than Utama show in the tab caption -->
          <!-- agents already show as an icon; other processes (npm, vim) are still named -->
          {@const idle = meta[t.focus]?.agent === "shell" && !meta[t.focus]?.busy ? meta[t.focus]?.shell : ""}
          {@const rest = [g?.repo ? (simple ? tt("helper.branch", { name: g.branch }) : g.branch) : "", where(meta[t.focus]?.cwd, w.root), ...agents.filter((a) => !AGENTS.includes(a!)), acctOf(t.focus), idle].filter((x) => x && x !== title(t)).join(" · ")}
          {#if !sp && (ag || stText(st) || rest)}
            <span class="sub" title={home(meta[t.focus]?.cwd)}>{#if panes(t.tree).length > 1}<!-- one dot per pane: a finished pane doesn't hide another that still works -->{#each panes(t.tree) as p (p)}<span class="dot pdot {stat(p) || 'idle'}" title="{meta[p]?.name} {helperStatus(p)}"></span>{/each}{/if}{#if ag || stText(st)}<span class="st {st}">{helperStatus(t.focus)}</span>{/if}{st === "blocked" || st === "approve" ? ` · ${tt("helper.open")}` : ""}{#if rest}{ag || stText(st) || panes(t.tree).length > 1 ? " · " : ""}{rest}{/if}</span>
          {/if}
          {#if showPreview && !sp && previews[t.focus] && st !== "blocked"}<span class="sub">{previews[t.focus]}</span>{/if}
        {/if}
      </button>
      {#if latestHelper?.parent === t.id && !asking}
        <div class="helper-tip" role="status">
          {helperTip ? tt("helper.tip", { name: title(t), key: combo("tab.helper.next") }) : tt("helper.ready")}
          <span class="helper-tip-actions"><button class="mini" onclick={() => { const child = w.tabs.find((x) => x.id === latestHelper?.id); if (child) openTab(wi, child); }}>{tt("helper.view")}</button>{#if helperTip}<button class="mini" onclick={dismissHelperTip}>{tt("helper.gotIt")}</button>{/if}</span>
        </div>
      {/if}
      {/if}
    {/each}
    {#if !w.collapsed}
      {#each rtabs.filter((x) => x.ws === w.id) as r (r.key)}
        <!-- 3b: recipe builder tab; one row per recipe, outside the pane tabs (no drag, no shortcut number) -->
        <div class="tab rtab" class:on={showKey === r.key} data-k={r.key} role="button" tabindex="0" title={r.name}
          onclick={() => showRecipe(r.key, wi)} onkeydown={(e) => e.key === "Enter" && showRecipe(r.key, wi)}>
          <span class="tt"><span class="aico" aria-hidden="true">▤</span>{tt("rb.tabName", { name: r.name || tt("rb.newName") })}</span>
          <span class="n"><span class="x" role="button" tabindex="-1" aria-label={tt("side.closeTab", { name: r.name || tt("rb.newName") })}
              onclick={(e) => (e.stopPropagation(), closeRecipe(r.key, wi))} onkeydown={(e) => e.key === "Enter" && (e.stopPropagation(), closeRecipe(r.key, wi))}>×</span></span>
          <span class="sub"><span class="st rst {r.st}">{tt("rb.tabSub", { s: r.st === "unsaved" ? tt("rb.unsaved") : r.st === "dirty" ? tt("rb.dirtyShort") : tOr(`hn.set.st.${r.st || "approved"}`, r.st) })}</span></span>
        </div>
      {/each}
    {/if}
    </div>
  {/if}
  {/each}
  {/each}
  <!-- FR-99 P1: used rarely, so it sits quietly under the list -->
  <button class="add wsnew" onclick={addWorkspace}>+ {simple ? tt("side.addProject") : "Workspace"}</button>
  {#if dragging}<div class="dropline" style:top="{dragging.line.top}px" style:left="{dragging.line.left}px" style:width="{dragging.line.width}px"></div>{/if}
  <!-- FR-82: update notice stays in the sidebar; daily controls live in the rail. -->
  {#if updNew}<button class="updbtn" aria-expanded={updOpen} onclick={() => (updOpen = !updOpen)}><i aria-hidden="true"></i>{tt("upd.pill", { v: upd?.latest ?? "" })}</button>{/if}
</aside>
{#if updOpen && updNew && upd}
  {@const lines = noteLines(upd.notes)}
  <div class="updcard" role="dialog" aria-label={tt("upd.title", { v: upd.latest ?? "" })}>
    <b>{tt("upd.title", { v: upd.latest ?? "" })}</b>
    <small>{tt("upd.sub", { cur: appVer })}{upd.published ? ` · ${new Date(upd.published).toLocaleDateString(loc(), { day: "numeric", month: "short" })}` : ""}</small>
    <!-- release notes come from the network: text only, never HTML -->
    {#if lines.length}<ul>{#each lines as l, i (i)}<li>{l}</li>{/each}</ul>{/if}
    <code class="updcmd">{upgradeCmd(upd)}</code>
    <small>{tt("upd.before")}</small>
    <span class="acts">
      <button class="mini" onclick={skipUpdate}>{tt("upd.skip")}</button>
      <button class="mini" onclick={() => invoke("open_url", { url: upd?.url ?? "https://github.com/AHanif52/gembala/releases" }).catch(() => {})}>{tt("upd.notes")}</button>
      <button class="mini pri" onclick={() => copy(upgradeCmd(upd!))}>{tt("upd.copy")}</button>
    </span>
  </div>
{/if}
<div class="sidegrip" style:left="{width + 41}px" onpointerdown={dragSide} role="separator" aria-orientation="vertical" aria-label={tt("side.width")}></div>

<style>
  .sidegrip {
    position: fixed;
    top: 0;
    bottom: 0;
    width: 7px;
    z-index: 4;
    cursor: col-resize;
  }
  .sidegrip:hover {
    background: linear-gradient(to right, transparent 3px, var(--muted) 3px, var(--muted) 4px, transparent 4px);
  }
  /* FR-52: vertical tabs per workspace; calm, only what helps the work (memory: clean Warp-style UI) */
  .side {
    position: fixed;
    inset: 0 auto 0 0;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 40px 8px 10px; /* top: macOS window buttons (transparent title bar) */
    border-right: 1px solid var(--line);
    background: var(--side); /* dark: slightly lighter than the terminal (like Warp); light: darker than the panes */
    overflow-y: auto;
    font: 13px system-ui, -apple-system, sans-serif;
    color: var(--fg);
    /* app chrome: dragging tabs/workspaces doesn't select text; inputs can still be selected */
    -webkit-user-select: none;
    user-select: none;
  }
  .side input {
    -webkit-user-select: text;
    user-select: text;
  }
  .drag {
    position: absolute;
    inset: 0 0 auto 0;
    height: 36px;
  }
  .side.full {
    padding-top: 10px;
  }
  /* the line under the window-button strip, continuing the rail's (Rail.svelte) */
  .side:not(.full) {
    background: linear-gradient(transparent 34px, var(--line) 34px 35px, transparent 35px) no-repeat, var(--side);
  }
  /* the hand cursor stays visible over any row while dragging */
  .side.dragging,
  .side.dragging * {
    cursor: grabbing !important;
  }
  .tab,
  .add,
  .ws {
    transition: background-color 120ms, color 120ms;
  }
  @media (prefers-reduced-motion: reduce) {
    .tab,
    .add,
    .ws {
      transition: none;
    }
  }
  .edit {
    width: 100%;
    box-sizing: border-box;
    padding: 5px 8px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    outline: none;
  }
  .ws {
    display: flex;
    align-items: baseline;
    gap: 6px;
    margin-top: 8px;
    padding: 2px 8px;
    border-radius: 4px;
    color: var(--muted);
    font-size: 12px;
    cursor: pointer;
  }
  .wsname {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--fg);
    font-weight: 600;
  }
  .ws:hover {
    color: var(--fg);
  }
  .wsadd {
    margin-left: auto;
    padding: 0 6px;
    border: 0;
    border-radius: 4px;
    background: none;
    color: var(--muted);
    font: 15px/1.2 system-ui, -apple-system, sans-serif;
    visibility: hidden;
    cursor: pointer;
  }
  .ws:hover .wsadd,
  .wsadd:focus-visible {
    visibility: visible;
  }
  .wsadd:hover {
    background: var(--line);
    color: var(--fg);
  }
  .empty-ws {
    margin-left: 4px;
  }
  .chev {
    width: 12px;
    margin-left: -6px;
    color: var(--muted);
    font-size: 10px;
  }
  /* pen 02: summary sits right after the name; the + button keeps the right edge */
  .wsum {
    flex-shrink: 0; /* long names get cut, the summary stays on one line */
    white-space: nowrap;
  }
  .x {
    border: 0;
    background: none;
    color: var(--muted);
    visibility: hidden;
    cursor: pointer;
  }
  /* tab/workspace drag (pen screen 09): source faded in place, copy follows the cursor, blue insertion line; no animation */
  .lift {
    opacity: 0.4;
  }
  .ws.target {
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }
  .dropline {
    position: fixed;
    z-index: 5;
    height: 2px;
    border-radius: 1px;
    background: var(--accent);
    pointer-events: none;
  }
  .tab .x {
    display: none;
  }
  .tab:hover .x {
    display: inline;
    visibility: visible;
  }
  .tab:hover .k {
    display: none;
  }
  .tab {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 0 6px;
    padding: 6px 8px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: default;
  }
  .tab:hover:not(.on) {
    background: color-mix(in srgb, var(--line) 55%, transparent);
  }
  .tab.on {
    background: var(--line);
  }
  .tab.rtab {
    cursor: pointer;
  }
  /* the muted caption fails 4.5:1 on the blue selected row in the light theme */
  .tab.rtab.on .rst {
    color: var(--fg);
  }
  .tab.helper {
    margin-left: 16px;
    border-left: 1px solid var(--line);
  }
  /* FR-116 (pen 48): the rail, one line down everything an agent started, stepped in from its owner's icon */
  .rel {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0 4px 4px 11px;
    padding-left: 4px;
    border-left: 1px solid color-mix(in srgb, var(--muted) 40%, transparent); /* --line can't be seen on the light workspace tint */
  }
  .rel.under {
    margin-left: 27px;
  }
  .relh,
  .relsub {
    padding: 1px 4px;
    color: var(--muted);
    font-size: 11px;
  }
  .relsub {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .rel .needsum {
    color: var(--tx-amber);
  }
  .tab.relrow {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 2px 4px;
    font-size: 12px;
    white-space: nowrap;
  }
  /* the dot and the status say it; a filled box per row is for tabs */
  .tab.relrow:not(.on):not(:hover) {
    background: none;
  }
  /* the name gives way first (whole in the tooltip), then the time: the status word is what tells a helper needs you */
  .relrow .cname {
    flex: 1 1 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  @container (max-width: 170px) {
    .relrow .age {
      display: none;
    }
  }
  .rlink {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 2px;
    padding: 1px 4px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--tx-blue) 15%, transparent);
    color: var(--tx-blue);
  }
  .rlink :global(.ic) {
    width: 10px;
    height: 10px;
  }
  /* FR-116 item 3: how much the rail holds, and its fold switch */
  .relchip {
    display: inline-block;
    padding: 0 5px;
    border: 1px solid color-mix(in srgb, var(--muted) 45%, transparent); /* --line disappears on the selected row */
    border-radius: 8px;
    cursor: pointer;
  }
  .relchip:hover {
    border-color: var(--muted);
    color: var(--fg);
  }
  .relchip i {
    margin-left: 3px;
    font-size: 9px;
    font-style: normal;
  }
  /* the chip sits where the shortcut was; the shortcut comes back on hover, next to it */
  .tab .n.haschip .k {
    display: none;
  }
  .tab:hover .n.haschip .k {
    display: inline;
    margin-right: 4px;
  }
  .n.haschip .x {
    margin-left: 4px;
  }
  .wsgit {
    display: inline-flex;
    flex: 0 1 auto;
    gap: 6px;
    min-width: 0;
    color: var(--muted);
    font-size: 11px;
    white-space: nowrap;
  }
  .wsgit .br {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .wsgit .ch {
    color: var(--tx-amber);
  }
  .wsgit .up {
    color: var(--tx-green);
  }
  .wsgit .down {
    color: var(--tx-red);
  }
  .helper-fold {
    border: 0;
    background: transparent;
    color: var(--muted);
    font: inherit;
    text-align: left;
    padding: 2px 8px 4px 34px;
    cursor: pointer;
    font-size: 11px;
  }
  .helper-tip {
    margin: 3px 8px 5px 24px;
    padding: 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    font-size: 11px;
  }
  .helper-tip-actions {
    display: flex;
    gap: 6px;
    margin-top: 6px;
  }
  .gico {
    margin-right: 4px;
    color: var(--muted);
  }
  .cst {
    margin-left: 8px;
    font-size: 11px;
  }
  .tab.helper .tt {
    display: flex;
    align-items: center;
    white-space: nowrap;
  }
  /* FR-82: update notice remains visible below the sidebar's workspace list. */
  .updbtn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    align-self: flex-end;
    margin-top: 4px;
    padding: 2px 8px;
    border: 1px solid color-mix(in srgb, var(--tx-green) 40%, transparent);
    border-radius: 999px;
    background: var(--card);
    color: var(--tx-green);
    font: 11px system-ui, -apple-system, sans-serif;
    white-space: nowrap;
  }
  .updbtn i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--tx-green);
  }
  .updcard {
    position: fixed;
    left: 52px;
    bottom: 40px;
    z-index: 7;
    display: flex;
    flex-direction: column;
    gap: 4px;
    width: 340px;
    max-width: calc(100vw - 16px);
    padding: 12px 14px;
    border: 1px solid color-mix(in srgb, var(--tx-green) 40%, transparent);
    border-radius: 8px;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
    box-shadow: 0 8px 24px #0008;
  }
  .updcard small {
    color: var(--muted);
    font-size: 11px;
  }
  .updcard ul {
    margin: 4px 0;
    padding-left: 16px;
    font-size: 12px;
  }
  .updcmd {
    margin: 4px 0;
    padding: 6px 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    font: 12px "SF Mono", Menlo, monospace;
  }
  /* FR-52: needs permission stands out most */
  .tab.blocked {
    background: rgba(217, 119, 6, 0.14);
  }
  /* FR-65: a card waiting for your OK, violet like its bell dot (FR-87) */
  .tab.approve {
    background: rgba(168, 85, 247, 0.12);
  }
  /* FR-52: tab color = thin line on the left */
  .tab.red { box-shadow: inset 3px 0 0 #ef4444; }
  .tab.orange { box-shadow: inset 3px 0 0 #f97316; }
  .tab.yellow { box-shadow: inset 3px 0 0 #eab308; }
  .tab.green { box-shadow: inset 3px 0 0 #22c55e; }
  .tab.blue { box-shadow: inset 3px 0 0 #3b82f6; }
  .tab.purple { box-shadow: inset 3px 0 0 #a855f7; }
  .tab.pink { box-shadow: inset 3px 0 0 #ec4899; }
  .tab.cyan { box-shadow: inset 3px 0 0 #06b6d4; }
  .tab.brown { box-shadow: inset 3px 0 0 #a16207; }
  /* FR-44 (mockup-warna-tab variant D, Gembala.pen 02): thin card tinted with the workspace color, no left line;
     no color = plain as before */
  .wsg {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  /* FR-114: host header above its workspaces (mockup 42) */
  .hostg {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 10px 2px 2px;
    font-size: 12px;
    font-weight: 600;
    color: var(--fg);
  }
  .hostg .hico {
    padding: 1px 2px;
    color: var(--muted);
  }
  .hostg .hname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hostg .hst {
    margin-left: auto;
    border: 0;
    background: none;
    padding: 0;
    font: inherit;
    font-size: 11px;
    font-weight: 400;
    color: var(--muted);
    white-space: nowrap;
  }
  .hostg .hst::before {
    content: "●";
    margin-right: 4px;
    color: var(--tx-amber);
  }
  .hostg .hst.ok::before {
    color: var(--tx-green);
  }
  .hostg .hst.connecting::before {
    color: var(--muted);
  }
  .hostg.cut .hst {
    cursor: pointer;
  }
  .hostg .hadd {
    border: 0;
    background: none;
    padding: 0 2px;
    font: inherit;
    color: var(--muted);
    cursor: pointer;
  }
  .hostg .hadd:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .wsg.red { --c: #ef4444; }
  .wsg.orange { --c: #f97316; }
  .wsg.yellow { --c: #eab308; }
  .wsg.green { --c: #22c55e; }
  .wsg.blue { --c: #3b82f6; }
  .wsg.purple { --c: #a855f7; }
  .wsg.pink { --c: #ec4899; }
  .wsg.cyan { --c: #06b6d4; }
  .wsg.brown { --c: #a16207; }
  .wsg:is(.red, .orange, .yellow, .green, .blue, .purple, .pink, .cyan, .brown) {
    margin-top: 6px;
    padding: 0 0 4px;
    border-radius: 6px;
    /* dark: based on the pane color, not the sidebar, so the block is darker than the sidebar (user feedback 4 Nov);
       light: tint over the sidebar (--ws-base transparent), because the light sidebar is already darker than the panes */
    background: color-mix(in srgb, var(--c) 5%, var(--ws-base));
  }
  .wsg:is(.red, .orange, .yellow, .green, .blue, .purple, .pink, .cyan, .brown) > .ws {
    margin-top: 4px;
    color: color-mix(in srgb, var(--c) 70%, var(--ws-mix));
  }
  /* Gembala.pen 02: workspace name bold in the workspace color */
  .wsg:is(.red, .orange, .yellow, .green, .blue, .purple, .pink, .cyan, .brown) > .ws .wsname {
    color: inherit;
  }
  /* active/hover tab in a colored block: tint of the block color, not a gray box */
  .wsg:is(.red, .orange, .yellow, .green, .blue, .purple, .pink, .cyan, .brown) .tab:hover:not(.on) {
    background: color-mix(in srgb, var(--c) 12%, transparent);
  }
  .wsg:is(.red, .orange, .yellow, .green, .blue, .purple, .pink, .cyan, .brown) .tab.on {
    background: color-mix(in srgb, var(--c) 24%, transparent);
  }
  .tt {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* status marks and small buttons: the same look as in the page's own style */
  .dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    margin: 0 7px 1px 0;
    border-radius: 50%;
    background: var(--line);
  }
  .dot.blocked {
    background: var(--dot-amber);
  }
  .dot.approve {
    background: var(--tx-purple);
  }
  .dot.done {
    background: var(--tx-green);
  }
  .dot.working {
    background: var(--tx-blue);
    animation: pulse 1.4s ease-in-out infinite; /* FR-52: working = pulsing */
  }
  /* FR-52: tab with several panes = one small dot per pane; idle pane = ring */
  .dot.pdot {
    width: 6px;
    height: 6px;
    margin-right: 3px;
  }
  .dot.pdot:last-of-type {
    margin-right: 7px;
  }
  .dot.idle {
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--muted);
  }
  .relrow .dot {
    flex: none;
    width: 6px;
    height: 6px;
    margin: 0;
  }
  .tab.helper .tt .dot {
    flex: none;
    margin-right: 4px;
  }
  @keyframes pulse {
    50% {
      opacity: 0.3;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dot.working {
      animation: none;
    }
  }
  .aico {
    display: inline-block;
    width: 1.1em;
    margin-right: 3px;
    font-weight: 700;
    text-align: center;
  }
  .aico.claude { color: var(--tx-claude); }
  .aico.omp { color: var(--tx-purple); }
  .aico.codex { color: var(--tx-codex); }
  .aico.opencode { color: var(--tx-blue); }
  .aico.commandcode { color: var(--tx-commandcode); }
  .aico.gemini { color: var(--tx-gemini); }
  .aico.agy { color: var(--tx-agy); }
  .relrow .aico {
    flex: none;
    margin: 0;
    font-size: 11px;
  }
  .tab.helper .tt .aico {
    margin-right: 1px;
  }
  .st.blocked {
    color: var(--tx-amber);
    font-weight: 600;
  }
  .st.approve {
    color: var(--tx-purple);
    font-weight: 600;
  }
  .st.done {
    color: var(--tx-green);
  }
  .st.working {
    color: var(--tx-blue);
  }
  .n {
    color: var(--muted);
    font-size: 11px;
  }
  .sub {
    grid-column: 1 / -1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    font-size: 11px;
  }
  .relrow .cst {
    flex: none;
    margin-left: 4px;
  }
  .relrow .cst:not(.blocked, .approve, .done, .working) {
    color: var(--muted);
  }
  .relrow .cst.blocked,
  .relrow .cst.approve {
    font-weight: 400;
  }
  .add {
    display: flex;
    justify-content: space-between;
    padding: 5px 8px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--muted);
    font: inherit;
    text-align: left;
  }
  .add:hover {
    color: var(--fg);
  }
  /* door to the ⌘P palette, shaped like a search box so it's easy to find; Gembala.pen 02: "+ Workspace" the same box */
  .add.find,
  .add.ask {
    border: 1px solid var(--line);
  }
  .add.ask {
    color: var(--fg);
  }
  /* a search icon + border lighting up on hover, so the box reads as a button that opens the palette */
  .add.find .fl {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .add.find:hover,
  .add.ask:hover {
    border-color: var(--muted);
  }
  .pfind {
    flex: none;
    width: 13px;
    height: 13px;
  }
  .mini {
    padding: 4px 10px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--card);
    color: var(--fg);
    font: inherit;
  }
  .mini.pri {
    border-color: var(--pri-line);
    background: rgba(59, 130, 246, 0.15);
  }
  .mini:hover {
    background: var(--line);
  }
  .acts {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
</style>
