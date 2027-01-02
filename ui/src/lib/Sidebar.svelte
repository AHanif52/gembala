<script lang="ts">
  // FR-119 (TECH 70.3, pen 54 and 48R): the sidebar. State and actions stay with the page; they arrive as props and in `fn`.
  import { invoke } from "@tauri-apps/api/core";
  import AgentBox from "$lib/AgentBox.svelte";
  import Icon, { type IconName } from "$lib/Icon.svelte";
  import NeedStrip from "$lib/NeedStrip.svelte";
  import NeedPage from "$lib/NeedPage.svelte";
  import SideFoot, { type FootProps } from "$lib/SideFoot.svelte";
  import type { NeedRow } from "$lib/attention";
  import { live as runLive, type Snap } from "$lib/harness";
  import { loc, t as tt, tn as ttn, tOr } from "$lib/i18n/state.svelte";
  import { combo, isMac } from "$lib/keys.svelte";
  import { panes } from "$lib/layout";
  import type { RTab } from "$lib/recipe-builder";
  import type { Host, HostState } from "$lib/remote";
  import { AGENTS, keepTab, muted, paneState, stageBar, statusCounts, type SideShow, type Tab, type Ws } from "$lib/sidebar";
  import { gb, portText, sum, type Load, type Port } from "$lib/load";
  import { crossLink, needsUser, ownerDot, relRows } from "$lib/subtabs";
  import { noteLines, upgradeCmd, type Upd } from "$lib/update";

  let {
    wss = $bindable(), editing = $bindable(), updOpen = $bindable(),
    at, meta, hosts, hostGroups, hostState, hostTry, hostUpd, hostEdit = $bindable(), runs, needList, order, rtabs, showKey, previews, showPreview, labels, loads, ports, shared, review, loadOpen, dragging,
    latestHelper, helperTip, asking, mdPane, simple, full, now, upd, updNew, appVer, width, foot, fn, compact = false, show, needOnly = $bindable(false),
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
    hostUpd: Record<string, { state: "wait" | "busy" | "error"; err?: string }>;
    hostEdit: { name: string; to: string } | null;
    runs: Record<string, Snap>;
    needList: NeedRow[];
    order: { wi: number; ti: number; t: Tab }[];
    rtabs: RTab[];
    showKey: string | null;
    previews: Record<number, string>;
    showPreview: boolean;
    labels: Record<number, string>; // FR-69: what the agent says it is doing
    ports: Record<number, Port[]>; // FR-134: by pane
    shared: Record<number, unknown[]>; // FR-131: files another working agent changed too, by pane
    review: { open: number; shown: boolean } | null; // FR-132: null = nothing finished yet
    loads: Record<string, Load>; // CPU and memory per machine ("" = this Mac); empty in Sederhana
    loadOpen: string | null; // whose load card is open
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
    foot: FootProps;
    fn: Record<string, (...a: any[]) => any>; // the page's own functions; they never change
    compact?: boolean; // FR-129 Ringkas (pen 197): one line per agent, no open card
    show: SideShow; // FR-129 (2): CPU/RAM, model and context, allowance rings
    needOnly?: boolean; // FR-129 (2): only what waits for the user (and the tab on screen)
  } = $props();
  let needAll = $state(false);

  // svelte-ignore state_referenced_locally
  const {
    acctOf, addHostWorkspace, addWorkspace, agentLabel, ago, asDot, boxDot, closeRecipe, closeTabs, connectHost, copy, dismissHelperTip,
    hostClick, hostLine, hostMenu, hostOld, hostShown, renameHost,
    dotOf, dragSide, goNeed, hasGridOf, helperDot, helperRows, helperStatus, home, hostName, jumpTo, needCountIn, needIcon,
    needSub, needTitle, needWho, newTab, newTask, openFlow, openLoad, openPalette, openPorts, openTab, paneAgent, paneCut, profileMenu, relLink, rowEnd, rowParams, saveEdit, sendNow,
    showRecipe, sideMenu, skipUpdate, splitOf, startDrag, startHelperDrag, stat, tabMenu, tabStatus, title, wsMenu, wsPane,
  } = fn;
  const ws = $derived(wss[at.ws]);
  const needSet = $derived(new Set(needList.map((r) => r.pane).filter((p): p is number => p !== null)));
  const kept = (w: Ws, t: Tab) => !needOnly || keepTab(t, w.tabs.filter((x) => x.parent === t.id), needSet, ws?.tabs[at.tab]?.id);
  /// FR-129 (2): the empty part of the sidebar has its own menu; nothing in the sidebar ever gets the webview's ("Reload")
  function sideClick(e: MouseEvent) {
    // a text field (rename) keeps the system menu: Paste, Cut
    if ((e.target as Element).closest("input, textarea")) return;
    e.preventDefault();
    if (!(e.target as Element).closest(".tab, .ws, .hostg, button, input, [role='button']")) sideMenu(e);
  }
  /// Ringkas head (pen 197): an icon per state instead of its word
  const HEAD_ICON: Record<string, IconName> = { need: "hand", work: "pulse", done: "check", stuck: "timer", cut: "cut" };
  const stateOf = (p: number) => paneState({ status: stat(p), limit: !!meta[p]?.limit, cut: paneCut(p) });
  const head = $derived(statusCounts(wss.flatMap((w) => w.tabs.flatMap((t) => panes(t.tree))).filter((p) => meta[p]).map(stateOf)));
  const pc = (n: number | null) => (n === null ? "" : `${Math.round(n)}%`);
  /// "2 working, 1 done": the helpers that don't need a look, in one line
  const calm = (kids: Tab[]) => statusCounts(kids.map((k) => stateOf(k.focus))).counts.map((c) => tt(`side.n.${c.word}`, { n: c.n })).join(", ");
  /// CPU of everything a workspace runs; only worth a mark when the machine feels it
  const heavy = (w: Ws) => sum(w.tabs.flatMap((t) => panes(t.tree)).map((p) => loads[w.host ?? ""]?.panes[p]).filter((u) => !!u)).cpu ?? 0;
  const code = (p: number, name: string) => (simple ? "" : [meta[p]?.name && meta[p].name !== name ? meta[p].name : "", meta[p]?.busy && !paneAgent(p) ? meta[p].busy : ""].filter(Boolean).join(" · "));
  /// everything the row has no room for: folder, branch, account, process, shortcut
  function tip(p: number, name: string, root: string, key = "") {
    const m = meta[p];
    const git = m?.git?.repo ? (simple ? tt("helper.branch", { name: m.git.branch }) : m.git.branch) : "";
    return [`${name}${helperStatus(p) ? ` · ${helperStatus(p)}` : ""}`, [home(m?.cwd) || root, git, acctOf(p), m?.busy && !AGENTS.includes(m.busy) ? m.busy : ""].filter(Boolean).join(" · "), key].filter(Boolean).join("\n");
  }
</script>

{#snippet status(r: { st: string; icon?: IconName; text: string })}
  <span class="right st {r.st}">{#if r.icon}<Icon name={r.icon} size={11} />{/if}{r.text}</span>
{/snippet}

{#snippet nameBox(kind: "tab" | "ws", label: string)}
  <!-- svelte-ignore a11y_autofocus -->
  <input class="edit" bind:value={editing!.value} onkeydown={(e) => e.key === "Enter" && saveEdit()} onblur={saveEdit} autofocus aria-label={label} />
{/snippet}

<!-- one tab: a row, or the card when it is the one on screen. `kids` = helpers it owns (its fold chip) -->
{#snippet tabRow(w: Ws, wi: number, t: Tab, helper: boolean, o: { dot: string; link: any; kids?: number; open?: boolean; subs?: number; key?: string })}
  {@const p = t.focus}
  {@const ps = panes(t.tree)}
  {@const sp = !helper && !!splitOf(t)}
  {@const on = at.ws === wi && ws?.tabs[at.tab]?.id === t.id && !showKey}
  {@const card = on && !sp && !compact}
  {@const name = title(t)}
  {@const ag = sp ? "" : paneAgent(p)}
  {@const sub = ps.length > 1 ? ttn("side.panes", ps.length) : code(p, name)}
  {@const text = labels[p] && labels[p] !== name ? labels[p] : showPreview ? (previews[p] ?? "") : ""}
  {@const ti = w.tabs.indexOf(t)}
  <button class="tab {t.color ?? ''}" class:on={card || (compact && on && !sp)} class:card data-wi={wi} data-ti={ti} data-k={t.id}
    class:lift={(dragging?.kind === "tab" && dragging.wi === wi && dragging.ti === ti) || (dragging?.kind === "ws" && dragging.wi === wi)}
    title={tip(p, name, w.root, helper ? tt("helper.shortcut", { next: combo("tab.helper.next"), prev: combo("tab.helper.prev") }) : (o.key ?? ""))}
    onpointerdown={(e) => (helper ? startHelperDrag(e, w, wi, t) : startDrag(e, "tab", wi, ti))} oncontextmenu={(e) => tabMenu(e, wi, t)} onclick={() => openTab(wi, t)}
    ondblclick={() => (editing = { kind: "tab", id: t.id, value: t.title || name })}>
    {#if editing?.kind === "tab" && editing.id === t.id}
      {@render nameBox("tab", tt("side.tabName"))}
    {:else}
      <span class="line">
        <AgentBox agent={ag} icon={ps.length > 1 ? "columns" : "terminal"} dot={ag || ps.length > 1 || o.dot !== "idle" ? boxDot(p, o.dot) : ""} big={card} off={paneCut(p)} />
        <span class="names" class:off={paneCut(p)}>
          <span class="name">{#if hasGridOf(t)}<span class="gico" title={tt("grid.tabTip")}><Icon name="grid" size={10} /></span>{/if}<b>{name}</b>{#if t.pinned}<span class="tmark" title={tt("side.pinned")}><Icon name="pin" size={10} /></span>{/if}{#if muted(t, now)}<span class="tmark" title={tt("side.muted")}><Icon name="bellOff" size={10} /></span>{/if}{#if mdPane !== null && ps.includes(mdPane)}<span class="md-dot">● md</span>{/if}</span>
          {#if card}<span class="code">{[simple ? (ag ? agentLabel(p) : "") : sub, acctOf(p)].filter(Boolean).join(" · ")}</span>{:else if sub && !compact}<span class="code">{sub}</span>{/if}
        </span>
        {#if o.link}<span class="away" role="img" title={tt("rel.link", { from: o.link.from, to: o.link.to })} aria-label={tt("rel.link", { from: o.link.from, to: o.link.to })}><Icon name={o.link.host && o.link.to === tt("host.thisMac") ? "laptop" : "server"} size={11} /></span>{/if}
        {#if o.subs}<span class="away" title={ttn("rel.subagents", o.subs)}><Icon name="bot" />{o.subs}</span>{/if}
        {#if o.kids && (o.open || sp)}
          {@const toggle = (e: Event) => (e.preventDefault(), e.stopPropagation(), (t.helpersOpen = !o.open))}
          <span class="fold relchip" role="button" tabindex="0" aria-expanded={!!o.open} aria-label={tt("rel.toggle", { n: o.kids })} title={tt("rel.toggle", { n: o.kids })}
            onpointerdown={(e) => e.stopPropagation()} ondblclick={(e) => e.stopPropagation()} onclick={toggle} onkeydown={(e) => (e.key === "Enter" || e.key === " ") && toggle(e)}>{o.kids}<Icon name={o.open ? "down" : "right"} size={10} /></span>
        {/if}
        {#if !compact}
          {@const mine = ps.flatMap((x) => ports[x] ?? [])}
          {#if mine.length}
            {@const show = (e: Event) => (e.preventDefault(), e.stopPropagation(), openPorts(mine[0].pane, e))}
            <span class="away portchip" role="button" tabindex="0" title={tt("port.title")} aria-label="{tt("port.title")}: {portText(mine)}"
              onpointerdown={(e) => e.stopPropagation()} ondblclick={(e) => e.stopPropagation()} onclick={show} onkeydown={(e) => (e.key === "Enter" || e.key === " ") && show(e)}><Icon name="globe" size={11} />{portText(mine)}</span>
          {/if}
        {/if}
        {#if ps.some((x) => shared[x])}<span class="away both" role="img" title={tt("share.row")} aria-label={tt("share.row")}><Icon name="files" size={12} /></span>{/if}
        <span class="end">
          {#if !sp}{@render status(rowEnd(p))}{/if}
          {#if card && o.key && !simple}<span class="key">{o.key}</span>{/if}
        </span>
        <span class="x" role="button" tabindex="-1" aria-label={tt("side.closeTab", { name })}
          onclick={(e) => (e.stopPropagation(), closeTabs(wi, [t]))} onkeydown={(e) => e.key === "Enter" && closeTabs(wi, [t])}><Icon name="x" size={12} /></span>
      </span>
      {#if card && text}<span class="task">{text}</span>{/if}
      {#if card && !simple}
        {@const m = meta[p]}
        {@const u = loads[w.host ?? ""]?.panes[p]}
        <!-- FR-119 item 2: a value nobody reported is left out, never guessed -->
        {#if show.model && ag && (m?.model || m?.ctx !== undefined)}
          <span class="facts">{#if m.model}<span class="model">{m.model}{m.effort ? ` ${m.effort}` : ""}</span>{/if}
            {#if m.ctx !== undefined}<span class="ctx" aria-hidden="true"><i style:width="{m.ctx}%"></i></span><span>{tt("side.ctx", { n: m.ctx })}</span>{/if}</span>
        {/if}
        {#if show.load && u}<span class="facts"><Icon name="cpu" size={11} />{#if u.cpu !== null}<span>CPU {pc(u.cpu)}</span>{/if}<span>RAM {gb(u.rss, loc())}</span></span>{/if}
      {/if}
    {/if}
  </button>
{/snippet}

<!-- FR-98: the `.full` padding also applies with a native frame (Linux), where there are no macOS window buttons -->
<aside class="side" aria-label={tt("menu.tab")} style:width="{width}px" style:--side-w="{width}px" class:dragging={!!dragging} class:full={full || !isMac} class:compact
  oncontextmenu={sideClick}>
  <!-- transparent title bar: window button area + window drag -->
  <div class="drag" data-tauri-drag-region></div>
  {#if head.bars.length}
    <div class="herd">
      <div class="bars" aria-hidden="true">{#each head.bars as b, i (i)}<i class={b}></i>{/each}</div>
      <!-- FR-119 pen 110: the "needs you" count opens the page with every waiting item -->
      <div class="counts">{#each head.counts as c (c.word)}{@const word = tt(simple && c.word === "need" ? "side.n.needSimple" : `side.n.${c.word}`, { n: c.n })}{#if compact && !HEAD_ICON[c.word]}<!-- Ringkas: idle isn't counted (pen 197) -->{:else if c.word === "need" && needList.length}<button class="need" aria-expanded={needAll} title={compact ? word : undefined} onclick={() => (needAll = !needAll)}>{#if compact}<Icon name="hand" size={12} />{c.n}{:else}{word}{/if}</button>{:else if compact}<span class={c.word} title={word}><Icon name={HEAD_ICON[c.word]} size={12} />{c.n}</span>{:else}<span class={c.word}>{word}</span>{/if}{/each}</div>
    </div>
  {/if}
  <div class="door">
    <button class="find" onclick={openPalette} title={tt("side.find")}><Icon name="search" /><span>{tt("side.search")}</span>{#if !simple}<kbd>{combo("tab.search")}</kbd>{/if}</button>
    <!-- FR-99 P1: the main door, named after what happens (not a "New task" label that reads like a to-do) -->
    <button class="ask" onclick={newTask} title={`${tt("hn.newTask")} ${combo("task.new")}`} aria-label={tt("hn.newTask")}><Icon name="plus" size={14} />{#if simple}<b>{tt("hn.newTask")}</b>{/if}</button>
  </div>
  <div class="list">
    {#if needOnly}
      <!-- FR-129 (2): the filter is on, so nobody looks gone -->
      <div class="filt" role="status"><Icon name="hand" size={11} /><span>{tt("side.needOnly")}</span><button class="mini" onclick={() => (needOnly = false)}>{tt("side.showAll")}</button></div>
    {/if}
    <NeedStrip rows={needList} {simple} nextKey={combo("pane.attention.next")} titleOf={needTitle} whoOf={needWho} iconOf={needIcon} dotOf={dotOf}
      paramsOf={rowParams} subOf={needSub} ageOf={(at) => ago(now - at)} onneed={goNeed} onsend={sendNow} {compact} />
    {#if review && !needOnly}
      <!-- FR-132 (pen 320, 321) -->
      <button class="revrow" class:on={review.shown} class:some={review.open} aria-expanded={review.shown} title={compact ? tt("rev.title") : undefined} onclick={fn.openReview}><Icon name="checks" size={14} /><b>{tt("rev.title")}</b><span>{compact ? review.open || "" : review.open ? tt("rev.left", { n: review.open }) : tt("rev.allShort")}</span></button>
    {/if}
    {#each hosts.length || !simple ? hostGroups : [{ key: "", name: "" }] as g (g.key)}
      {@const st = g.key ? hostShown(g.key) : "ok"}
      <!-- FR-125: an update on offer or running shows in place of the green dot -->
      {@const note = !!g.key && (st !== "ok" || hostOld(g.key) || !!hostUpd[g.key])}
      {#if g.name}
        <!-- FR-114: the machine is the top level; right click or ⋯ = its menu -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="hostg" class:later={!!g.key} oncontextmenu={(e) => g.key && hostMenu(e, g.key)}>
          <Icon name={g.key ? "server" : "laptop"} size={11} />
          {#if g.key && hostEdit?.name === g.key}
            <!-- svelte-ignore a11y_autofocus -->
            <input class="hname" autofocus maxlength="40" bind:value={hostEdit.to} aria-label={tt("set.host.rename")} placeholder={g.key}
              onkeydown={(e) => { e.stopPropagation(); if (e.key === "Enter") e.currentTarget.blur(); else if (e.key === "Escape") hostEdit = null; }}
              onblur={() => { if (hostEdit) renameHost(hostEdit.name, hostEdit.to); hostEdit = null; }} />
          {:else}
            <span class="hname" title={g.key}>{g.name}</span>
          {/if}
          {#if g.key && !note}<i class="up" title={tt("host.on")}></i>{:else if g.key}<button class="hst" title={hostTry[g.key]?.why || g.key} onclick={() => hostClick(g.key)}>{#if st !== "ok"}<Icon name="cut" size={11} />{/if}{st === "lost" ? tt("side.cut") : st === "locked" ? tt("host.locked") : hostLine(g.key)}</button>{/if}
          {#if show.load && loads[g.key]}
            {@const l = loads[g.key]}
            <button class="hload" title={tt("side.load", { name: g.name })} aria-expanded={loadOpen === g.key} onclick={() => openLoad(loadOpen === g.key ? null : g.key)}>{#if l.cpu !== null}<span>CPU {pc(l.cpu)}</span>{/if}<span>{gb(l.used, loc())}</span></button>
          {/if}
          <button class="hadd" title={g.key ? tt("host.addWs") : tt("side.addWs")} aria-label={g.key ? tt("host.addWs") : tt("side.addWs")} disabled={st !== "ok"} onclick={() => (g.key ? addHostWorkspace(g.key) : addWorkspace())}><Icon name="plus" /></button>
          {#if g.key}<button class="hadd" title={tt("hostm.more", { host: g.name })} aria-label={tt("hostm.more", { host: g.name })} onclick={(e) => hostMenu(e, g.key)}><Icon name="dots" /></button>{/if}
        </div>
        {#if g.key && (st === "lost" || st === "outdated" || st === "newer" || st === "locked")}
          <div class="again"><span>{st === "outdated" ? tt("host.outdated") : st === "newer" ? tt("host.newer") : st === "locked" ? tt("host.lockedWhy") : tt("side.retry", { s: Math.max(0, Math.ceil(((hostTry[g.key]?.at ?? now) - now) / 1000)) })}</span>
            <button onclick={() => hostClick(g.key)}>{st === "locked" ? tt("host.unlock") : tt("host.connectNow")}</button></div>
        {/if}
      {/if}
      {#each wss as w, wi (w.id)}
        {#if (w.host ?? "") === g.key}
          {@const liftWs = dragging?.kind === "ws" && dragging.wi === wi}
          {@const need = needCountIn(wi)}
          <div class="wsg" class:target={dragging?.kind === "tab" && dragging.over.wi === wi && dragging.wi !== wi}>
            <!-- FR-44: click the title = expand/collapse; rename through right click or the palette -->
            <div class="ws" data-wi={wi} data-k="{w.id}:h" class:lift={liftWs}
              role="button" tabindex="0" aria-expanded={!w.collapsed} title={w.root}
              onclick={() => editing?.id !== w.id && (w.collapsed = !w.collapsed)}
              onkeydown={(e) => e.key === "Enter" && e.target === e.currentTarget && (w.collapsed = !w.collapsed)}
              onpointerdown={(e) => startDrag(e, "ws", wi)} oncontextmenu={(e) => wsMenu(e, wi)}>
              {#if editing?.kind === "ws" && editing.id === w.id}
                {@render nameBox("ws", tt("side.wsName"))}
              {:else}
                <i class="sw {w.color ?? ''}" aria-hidden="true"></i>
                <span class="wsname" title={w.name}>{w.name}</span>
                {#if !w.collapsed && !simple && !compact}
                  {@const g = meta[wsPane(w) ?? 0]?.git}
                  {#if g?.repo && g.branch}
                    <span class="wsgit" title={tt("ws.git", { branch: g.branch, files: g.files ?? 0, ahead: g.ahead ?? 0, behind: g.behind ?? 0 })}><span class="br">{g.branch}</span>{#if g.files}<span>{ttn("side.files", g.files)}</span>{/if}{#if g.ahead}<span>↑{g.ahead}</span>{/if}{#if g.behind}<span>↓{g.behind}</span>{/if}</span>
                  {/if}
                {:else if w.collapsed && simple}
                  <span class="wsgit">{ttn("side.tabs", w.tabs.length)}</span>
                {/if}
                <span class="wsend">
                  {#if w.collapsed && heavy(w) >= 20}<span class="hot"><Icon name="cpu" size={11} />{pc(heavy(w))}</span>{/if}
                  {#if need}<span class="need" title={tt("need.inWs", { n: need })}><Icon name="hand" size={11} />{need}</span>{/if}
                  <!-- FR-44: a folded workspace still shows who is in it and what they are doing -->
                  {#if w.collapsed && !simple && !compact}{#each w.tabs.slice(0, 4) as t (t.id)}{@const st = tabStatus(t)}<span class="mini-a" title={title(t)}><AgentBox agent={paneAgent(t.focus)} dot={paneAgent(t.focus) || st ? boxDot(t.focus, asDot(st)) : ""} off={paneCut(t.focus)} /></span>{/each}{#if w.tabs.length > 4}<span>+{w.tabs.length - 4}</span>{/if}{/if}
                  <!-- FR-52: new tab in THIS workspace; right click/Option = pick a profile -->
                  <button class="wsadd" title={tt("side.newTabTip", { name: w.name })} aria-label={tt("side.newTabAria", { name: w.name })}
                    onpointerdown={(e) => e.stopPropagation()}
                    onclick={(e) => (e.stopPropagation(), e.altKey ? profileMenu(e, wi) : newTab(undefined, wi))}
                    oncontextmenu={(e) => profileMenu(e, wi)}><Icon name="plus" /></button>
                  <span class="chev"><Icon name={w.collapsed ? "right" : "down"} /></span>
                </span>
              {/if}
            </div>
            {#if !w.collapsed}
              {#if !w.tabs.length}
                <button class="quiet" data-wi={wi} data-k="{w.id}:e" class:lift={liftWs} onclick={() => newTab(undefined, wi)}><Icon name="plus" />Tab</button>
              {/if}
              {#each helperRows(w) as row (`${row.kind}:${row.tab.id}:${row.pane ?? ""}`)}
                {@const t = row.tab as Tab}
                {#if !kept(w, t)}
                  <!-- FR-129 (2): filtered out: nothing waits for the user here -->
                {:else if row.kind === "tab"}
                  {@const kids = w.tabs.filter((x) => x.parent === t.id)}
                  {@const n = order.findIndex((o) => o.t === t)}
                  <!-- FR-116 item 4: a helper that needs the user colors its owner's dot, also while the rail is folded -->
                  {@render tabRow(w, wi, t, false, {
                    dot: ownerDot(asDot(tabStatus(t)), kids.map(helperDot)), kids: kids.length, open: row.open,
                    subs: simple || splitOf(t) ? 0 : (meta[t.focus]?.subagents ?? 0), key: n >= 0 && n < 9 ? combo(`tab.goto.${n + 1}`) : "",
                    link: crossLink({ ws: w.name, host: hostGroups.find((h) => h.key === (w.host ?? ""))?.name ?? "" }, { ws: w.name, host: hostName(t.focus) }),
                  })}
                  {#if kids.length && !row.open && !splitOf(t)}
                    <!-- FR-119 item 2: folded, a helper that needs the user keeps its own row; the others share one line -->
                    {@const rest = kids.filter((k) => !needsUser(helperDot(k)))}
                    <div class="rel">
                      {#each kids.filter((k) => needsUser(helperDot(k))) as k (k.id)}{@render tabRow(w, wi, k, true, { dot: helperDot(k), link: relLink(w, t.focus, k.focus) })}{/each}
                      {#if rest.length}
                        <button class="quiet sum" aria-expanded="false" title={tt("rel.toggle", { n: kids.length })} onclick={() => (t.helpersOpen = true)}>
                          {#each rest.slice(0, 3) as k (k.id)}<AgentBox agent={paneAgent(k.focus)} dot={boxDot(k.focus, helperDot(k))} off={paneCut(k.focus)} />{/each}<span class="calm">{calm(rest)}</span><Icon name="right" /></button>
                      {/if}
                    </div>
                  {/if}
                  {#if latestHelper?.parent === t.id && !asking}
                    <div class="helper-tip" role="status">
                      {helperTip ? tt("helper.tip", { name: title(t), key: combo("tab.helper.next") }) : tt("helper.ready")}
                      <span class="acts"><button class="mini" onclick={() => { const child = w.tabs.find((x) => x.id === latestHelper?.id); if (child) openTab(wi, child); }}>{tt("helper.view")}</button>{#if helperTip}<button class="mini" onclick={dismissHelperTip}>{tt("helper.gotIt")}</button>{/if}</span>
                    </div>
                  {/if}
                {:else if row.kind === "rel"}
                  {@const kids = (row.children ?? []) as Tab[]}
                  {#if kids.length}
                    <!-- FR-116 (TECH 65): the rail, one line down everything an agent started -->
                    <div class="rel" class:under={row.pane !== undefined}>
                      {#each relRows(kids, 0, (c: Tab) => ({ dot: helperDot(c) })) as r (r.kind === "rel" ? r.tab.id : r.kind)}
                        {#if r.kind === "relHead"}
                          {#if simple}<div class="relh">{tt("rel.head", { n: r.count })}{#if r.needs}{" "}<span class="need">{tt("rel.needsSimple", { n: r.needs })}</span>{/if}</div>{/if}
                        {:else if r.kind === "rel"}
                          {@render tabRow(w, wi, r.tab, true, { dot: r.dot, link: relLink(w, row.pane ?? t.focus, r.tab.focus) })}
                        {/if}
                      {/each}
                    </div>
                  {/if}
                {:else if row.kind === "pane"}
                  <!-- FR-101 item 1 (TECH 29): a tab split by hand lists its agents as rows under the title; their helpers hang below them -->
                  {@const p = row.pane!}
                  {@const pa = paneAgent(p)}
                  {@const name = pa ? agentLabel(p) : (meta[p]?.busy ?? tt("tab.term"))}
                  {@const subs = simple ? 0 : (meta[p]?.subagents ?? 0)}
                  <div class="rel">
                    <button class="tab pane" class:on={at.ws === wi && ws?.tabs[at.tab] === t && t.focus === p} title={tip(p, name, w.root)} onclick={() => jumpTo(p)}>
                      <span class="line">
                        <AgentBox agent={pa} dot={boxDot(p, ownerDot(asDot(stat(p)), w.tabs.filter((x) => x.parent === t.id && x.opener === p).map(helperDot)))} off={paneCut(p)} />
                        <span class="names"><span class="name"><b>{name}</b></span>{#if !simple}<span class="code">{meta[p]?.name}</span>{/if}</span>
                        {#if subs}<span class="away" title={ttn("rel.subagents", subs)}><Icon name="bot" />{subs}</span>{/if}
                        {#if shared[p]}<span class="away both" role="img" title={tt("share.row")} aria-label={tt("share.row")}><Icon name="files" size={12} /></span>{/if}
                        <span class="end">{@render status(rowEnd(p))}</span>
                      </span>
                    </button>
                  </div>
                {:else}
                  <div class="rel"><button class="quiet" aria-expanded={!!t.shellsOpen} onclick={() => (t.shellsOpen = !t.shellsOpen)}><Icon name={t.shellsOpen ? "down" : "right"} size={10} />{tt("split.shells", { n: row.count ?? 0 })}</button></div>
                {/if}
              {/each}
              {#if runs[w.id]}
                {@const run = runs[w.id]}
                {@const bar = stageBar(run)}
                {@const dot = run.state === "gate" ? "approve" : run.state === "done" ? "done" : run.state === "halted" ? "stuck" : run.state === "running" ? "working" : "idle"}
                <button class="tab run {dot}" title={run.name} onclick={() => openFlow(wi)}>
                  <span class="line">
                    <AgentBox icon="workflow" {dot} />
                    <span class="names"><span class="name"><b>{run.name}</b></span>{#if runLive(run)}<span class="code">{tt("side.stage", { i: bar.at, n: bar.marks.length })}</span>{/if}</span>
                    <span class="end"><span class="right st {dot}">{tOr(`hn.state.${run.state}`, run.state)}</span></span>
                  </span>
                  <span class="stages" aria-hidden="true">{#each bar.marks as m, i (i)}<i class={m}></i>{/each}</span>
                </button>
              {/if}
              {#each rtabs.filter((x) => x.ws === w.id) as r (r.key)}
                <!-- 3b: recipe builder tab; one row per recipe, outside the pane tabs (no drag, no shortcut number) -->
                <div class="tab rtab" class:on={showKey === r.key} data-k={r.key} role="button" tabindex="0" title={r.name}
                  onclick={() => showRecipe(r.key, wi)} onkeydown={(e) => e.key === "Enter" && showRecipe(r.key, wi)}>
                  <span class="line">
                    <AgentBox icon="workflow" />
                    <span class="names"><span class="name"><b>{tt("rb.tabName", { name: r.name || tt("rb.newName") })}</b></span></span>
                    <span class="end"><span class="right">{r.st === "unsaved" ? tt("rb.unsaved") : r.st === "dirty" ? tt("rb.dirtyShort") : tOr(`hn.set.st.${r.st || "approved"}`, r.st)}</span></span>
                    <span class="x" role="button" tabindex="-1" aria-label={tt("side.closeTab", { name: r.name || tt("rb.newName") })}
                      onclick={(e) => (e.stopPropagation(), closeRecipe(r.key, wi))} onkeydown={(e) => e.key === "Enter" && (e.stopPropagation(), closeRecipe(r.key, wi))}><Icon name="x" size={12} /></span>
                  </span>
                </div>
              {/each}
            {/if}
          </div>
        {/if}
      {/each}
    {/each}
    <!-- FR-99 P1: used rarely, so it sits quietly under the list; Lengkap has it on the machine's row -->
    {#if simple}<button class="quiet" onclick={addWorkspace}><Icon name="plus" />{tt("side.newProject")}</button>{/if}
  </div>
  {#if dragging}<div class="dropline" style:top="{dragging.line.top}px" style:left="{dragging.line.left}px" style:width="{dragging.line.width}px"></div>{/if}
  <!-- FR-82 -->
  {#if updNew}<button class="updbtn" aria-expanded={updOpen} onclick={() => (updOpen = !updOpen)}><Icon name="up" size={13} /><span>{tt("upd.pill", { v: upd?.latest ?? "" })}</span><Icon name="right" /></button>{/if}
  <SideFoot {...foot} />
</aside>
{#if updOpen && updNew && upd}
  {@const lines = noteLines(upd.notes)}
  <div class="updcard" role="dialog" aria-label={tt("upd.title", { v: upd.latest ?? "" })}>
    <b>{tt("upd.title", { v: upd.latest ?? "" })}</b>
    <small>{tt("upd.sub", { cur: appVer })}{upd.published ? ` · ${new Date(upd.published).toLocaleDateString(loc(), { day: "numeric", month: "short" })}` : ""}</small>
    <!-- release notes come from the network: text only, never HTML -->
    <!-- FR-119 pen 104: a centered dialog; notes boxed, the command with its copy button, skip as plain text on the left -->
    {#if lines.length}<ul>{#each lines as l, i (i)}<li>{l}</li>{/each}</ul>{/if}
    <b class="updh">{tt("upd.run")}</b>
    <span class="updcmd"><code>{upgradeCmd(upd)}</code><button class="mini" onclick={() => copy(upgradeCmd(upd!))}>{tt("upd.copy")}</button></span>
    <small>{tt("upd.before")}</small>
    <span class="acts">
      <button class="mini plain" onclick={skipUpdate}>{tt("upd.skip")}</button>
      <span class="grow"></span>
      <button class="mini" onclick={() => invoke("open_url", { url: upd?.url ?? "https://github.com/AHanif52/gembala/releases" }).catch(() => {})}>↗ {tt("upd.notes")}</button>
      <button class="mini" onclick={() => (updOpen = false)}>{tt("upd.later")}</button>
    </span>
  </div>
{/if}
{#if needAll && needList.length}
  <NeedPage rows={needList} left={width} nextKey={combo("pane.attention.next")} titleOf={needTitle} whoOf={needWho} iconOf={needIcon} {dotOf}
    paramsOf={rowParams} ageOf={(at) => ago(now - at)} onneed={goNeed} onsend={sendNow} onclose={() => (needAll = false)} />
{/if}
{#if !compact}<div class="sidegrip" style:left="{width - 3}px" onpointerdown={dragSide} role="separator" aria-orientation="vertical" aria-label={tt("side.width")}></div>{/if}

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
  .side {
    --row: var(--side); /* what a status dot is cut out of (AgentBox) */
    position: fixed;
    inset: 0 auto 0 0;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 40px 8px 10px; /* top: macOS window buttons (transparent title bar) */
    border-right: 1px solid var(--line);
    background: var(--side);
    font: 12px system-ui, -apple-system, sans-serif;
    color: var(--fg);
    /* app chrome: dragging tabs/workspaces doesn't select text; inputs can still be selected */
    -webkit-user-select: none;
    user-select: none;
  }
  .side.full {
    padding-top: 10px;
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
  .list {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-height: 0;
    margin: 0 -8px;
    padding: 0 8px 8px;
    overflow: hidden auto;
  }
  /* the hand cursor stays visible over any row while dragging */
  .side.dragging,
  .side.dragging * {
    cursor: grabbing !important;
  }
  button {
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  button:focus-visible,
  [role="button"]:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }

  /* the whole herd at a glance: one bar per pane, then the numbers */
  .herd {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 7px;
    padding: 0 2px 8px;
  }
  .bars {
    display: flex;
    gap: 3px;
  }
  .bars i {
    flex: 1;
    min-width: 1px;
    height: 6px;
    border-radius: 3px;
    background: var(--dot-idle);
  }
  .bars .need { background: var(--dot-amber); }
  .bars .approve { background: var(--tx-purple); }
  .bars .work { background: var(--tx-blue); }
  .bars .done { background: var(--tx-green); }
  .bars .stuck { background: var(--tx-red); }
  .bars .cut {
    box-sizing: border-box;
    border: 1px solid var(--dot-idle);
    background: none;
  }
  .counts {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 2px 8px;
    color: var(--muted);
    font-size: 11px;
  }
  .counts .need {
    color: var(--tx-amber);
    font-weight: 600;
  }
  .counts button.need {
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    cursor: pointer;
  }
  .counts .work { color: var(--tx-blue); }
  .counts .done { color: var(--tx-green); }
  .counts .stuck { color: var(--tx-red); }

  .door {
    display: flex;
    flex: none;
    gap: 6px;
  }
  .find,
  .ask {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    border-radius: 7px;
  }
  .find {
    flex: 1;
    min-width: 0;
    padding: 0 9px;
    background: var(--field);
    color: var(--muted);
  }
  .find span {
    flex: 1;
    overflow: hidden;
    white-space: nowrap;
  }
  .find:hover {
    color: var(--fg);
  }
  .find kbd {
    font: 11px system-ui, -apple-system, sans-serif;
  }
  .ask {
    flex: none;
    gap: 6px;
    padding: 0 8px;
    background: var(--fg);
    color: var(--side);
  }
  .ask:hover {
    background: color-mix(in srgb, var(--fg) 88%, var(--side));
  }

  /* FR-129 Ringkas (pen 197): counts as icons, search and + beside them on the same line, the machine's CPU only */
  .compact .bars,
  .compact .find span,
  .compact .find kbd,
  .compact .hload span:not(:first-child),
  .compact .hadd {
    display: none;
  }
  .compact .herd {
    padding-right: 64px;
  }
  .compact .counts {
    justify-content: flex-start;
    align-items: center;
    gap: 10px;
    height: 26px;
    font-size: 12px;
  }
  .compact .counts > * {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .compact .herd + .door {
    align-self: flex-end;
    margin: -34px 0 8px;
  }
  .compact .door {
    gap: 4px;
  }
  .compact :is(.find, .ask) {
    flex: none;
    justify-content: center;
    width: 26px;
    height: 26px;
    padding: 0;
  }
  /* FR-129 (2): the "needs you" filter is on */
  .revrow { display: flex; flex: none; align-items: center; gap: 8px; min-height: 32px; padding: 0 10px; border: 0; border-radius: 8px; background: var(--field); color: var(--fg); font: inherit; text-align: left; cursor: pointer; }
  .revrow.on { background: var(--btn); }
  .revrow b { flex: 1; font-weight: 600; }
  .revrow span { color: var(--muted); font-size: 11px; white-space: nowrap; }
  .revrow > :global(svg) { flex: none; color: var(--muted); }
  .revrow.some > :global(svg) { color: var(--tx-green); }
  .revrow:focus-visible { outline: 2px solid var(--accent); outline-offset: -1px; }
  .filt {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border-radius: 6px;
    background: var(--field);
    color: var(--tx-amber);
    font-size: 11px;
  }
  .filt span {
    flex: 1;
  }

  .tmark {
    display: inline-flex;
    margin-left: 4px;
    color: var(--muted);
    vertical-align: -1px;
  }

  .hostg {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
    height: 24px;
    padding: 0 8px;
    color: var(--muted);
    font-size: 11px;
  }
  .hostg.later {
    margin-top: 6px;
    padding-top: 4px;
    border-top: 1px solid var(--rail);
  }
  .hname {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }
  .hst {
    display: flex;
    align-items: center;
    gap: 4px;
    color: var(--tx-red);
  }
  .hostg .up {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--tx-green);
  }
  .hload {
    display: flex;
    flex: none;
    gap: 8px;
    margin: 0 -4px;
    padding: 2px 4px;
    border-radius: 4px;
    font-variant-numeric: tabular-nums;
  }
  .hload:hover,
  .hload[aria-expanded="true"] {
    background: var(--line);
    color: var(--fg);
  }
  .hot {
    display: flex;
    align-items: center;
    gap: 4px;
    color: var(--fg);
    font-weight: 500;
  }
  .hadd,
  .wsadd {
    display: grid;
    place-items: center;
    padding: 3px;
    margin: -3px;
    border-radius: 4px;
    color: var(--muted);
  }
  .hadd:hover:not(:disabled),
  .wsadd:hover {
    background: var(--line);
    color: var(--fg);
  }
  .hadd:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .again {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 38px;
    padding: 0 8px;
    border-radius: 8px;
    background: color-mix(in srgb, var(--tx-red) 14%, var(--side));
  }
  .again button {
    padding: 4px 8px;
    border-radius: 6px;
    background: var(--fg);
    color: var(--side);
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
  }

  .wsg {
    display: flex;
    flex: none;
    flex-direction: column;
    border-radius: 8px;
  }
  /* pen 54 "Seret tab": the workspace a tab would land in */
  .wsg.target {
    background: color-mix(in srgb, var(--accent) 14%, transparent);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .ws {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 8px;
    border-radius: 6px;
    cursor: pointer;
  }
  .sw {
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 2.5px;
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
  .wsname {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
  }
  .wsgit {
    display: flex;
    flex: 0 1 auto;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
    color: var(--muted);
    font-size: 11px;
    white-space: nowrap;
  }
  .br {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .wsend {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
    margin-left: auto;
    color: var(--muted);
    font-size: 11px;
  }
  .need {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--tx-amber);
  }
  .wsadd {
    display: none;
  }
  .ws:hover .wsadd,
  .ws:focus-within .wsadd {
    display: grid;
  }

  .tab {
    display: flex;
    flex: none;
    flex-direction: column;
    justify-content: center;
    box-sizing: border-box;
    width: 100%;
    min-height: 28px;
    padding: 0 8px;
    border-radius: 6px;
    cursor: default;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
  }
  .names {
    display: flex;
    flex: 1;
    align-items: baseline;
    gap: 6px;
    min-width: 0;
    white-space: nowrap;
  }
  .name {
    display: flex;
    flex: 0 1 auto;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }
  .name b {
    overflow: hidden;
    text-overflow: ellipsis;
    font-weight: 500;
  }
  .names.off,
  .names.off b {
    color: var(--muted);
  }
  /* the code gives way first: it is in the tooltip, the name is what people look for */
  .code {
    flex: 0 1000 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
    font-size: 11px;
  }
  .gico {
    color: var(--muted);
  }
  .away {
    display: flex;
    flex: none;
    align-items: center;
    gap: 3px;
    color: var(--muted);
    font-size: 11px;
  }
  .portchip:hover {
    color: var(--fg);
  }
  .portchip:focus-visible {
    border-radius: 4px;
    outline: 2px solid var(--accent);
  }
  .fold {
    display: flex;
    flex: none;
    align-items: center;
    gap: 1px;
    margin: 0 -4px;
    padding: 2px 4px;
    border-radius: 4px;
    color: var(--muted);
    font-size: 11px;
    cursor: pointer;
  }
  .fold:hover {
    background: var(--line);
    color: var(--fg);
  }
  .end {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: flex-end;
    gap: 2px;
  }
  .right,
  .key {
    display: flex;
    align-items: center;
    gap: 4px;
    color: var(--muted);
    font-size: 11px;
    white-space: nowrap;
  }
  .st.blocked { color: var(--tx-amber); }
  .st.approve { color: var(--tx-purple); }
  .away.both { color: var(--tx-amber); }
  .st.done { color: var(--tx-green); }
  .st.working { color: var(--tx-blue); }
  .st.stuck { color: var(--tx-red); }
  /* closing takes the place of the status while the cursor is on the row */
  .x {
    display: none;
    flex: none;
    padding: 2px;
    border-radius: 4px;
    color: var(--muted);
    cursor: pointer;
  }
  .x:hover {
    background: var(--line);
    color: var(--fg);
  }
  .tab:hover .x {
    display: block;
  }
  .tab:hover .x:not(:only-child) {
    margin-left: -3px;
  }
  .tab:not(.card, .pane, .run):hover .end {
    display: none;
  }
  .tab:hover:not(.on) {
    --row: color-mix(in srgb, var(--on) 60%, var(--side));
    background: var(--row);
  }
  .tab.on {
    --row: var(--on);
    background: var(--on);
  }
  /* the tab on screen: a card with what it is working on */
  .tab.card {
    gap: 9px;
    margin: 1px 0;
    padding: 10px;
    border-radius: 8px;
  }
  .card .names {
    flex-direction: column;
    align-items: stretch;
    gap: 2px;
  }
  .card .code {
    flex: none;
  }
  .card .name b {
    font-weight: 600;
  }
  .task {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    line-height: 1.35;
  }
  .facts {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--muted);
    font-size: 11px;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .model {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ctx {
    flex: 1;
    min-width: 24px;
    height: 4px;
    overflow: hidden;
    border-radius: 2px;
    background: var(--rail);
  }
  .ctx i {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: var(--tx-blue);
  }
  .sum {
    gap: 7px;
    font-size: 11px;
  }
  .calm {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
  .edit {
    box-sizing: border-box;
    width: 100%;
    padding: 4px 7px;
    border: 1px solid var(--accent);
    border-radius: 5px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    outline: none;
  }

  .rel {
    display: flex;
    flex-direction: column;
    margin-left: 17px;
    padding-left: 8px;
    border-left: 1px solid var(--rail);
  }
  .rel.under {
    margin-left: 42px;
  }
  .relh {
    padding: 4px 8px 2px;
    color: var(--muted);
    font-size: 11px;
  }
  .stages {
    display: flex;
    gap: 3px;
    padding: 0 0 6px 27px;
  }
  .stages i {
    flex: 1;
    height: 3px;
    border-radius: 1.5px;
    background: var(--rail);
  }
  .stages .done { background: var(--tx-green); }
  .stages .now { background: var(--tx-blue); }
  .approve .stages .now { background: var(--tx-purple); }
  .stuck .stages .now { background: var(--tx-red); }
  .tab.run .line {
    min-height: 26px;
  }
  .quiet {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 8px;
    color: var(--muted);
  }
  .quiet:hover {
    color: var(--fg);
  }
  .helper-tip {
    margin: 3px 8px 5px 24px;
    padding: 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    font-size: 11px;
  }
  .helper-tip .acts {
    justify-content: flex-start;
    margin-top: 6px;
  }

  /* tab/workspace drag (pen 54): source faded in place, copy follows the cursor, blue insertion line; no animation */
  .lift {
    opacity: 0.4;
  }
  .dropline {
    position: fixed;
    z-index: 5;
    height: 2px;
    border-radius: 1px;
    background: var(--accent);
    pointer-events: none;
  }

  .updbtn {
    display: flex;
    flex: none;
    align-items: center;
    gap: 7px;
    height: 28px;
    padding: 0 8px;
    border-radius: 6px;
    color: var(--tx-green);
    font-size: 11px;
  }
  .updbtn span {
    flex: 1;
  }
  .updbtn:hover {
    background: color-mix(in srgb, var(--tx-green) 10%, transparent);
  }
  .updcard {
    position: fixed;
    left: 50%;
    top: 45%;
    z-index: 9;
    display: flex;
    flex-direction: column;
    gap: 8px;
    box-sizing: border-box;
    width: 560px;
    max-width: calc(100vw - 32px);
    padding: 20px 24px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
    box-shadow: 0 16px 48px rgba(0, 0, 0, 0.35);
    transform: translate(-50%, -50%);
  }
  .updcard > b:first-child {
    font-size: 17px;
  }
  .updcard small {
    color: var(--muted);
    font-size: 12px;
  }
  .updcard ul {
    margin: 6px 0;
    padding: 12px 16px 12px 32px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--bg);
    font-size: 13px;
    line-height: 1.7;
  }
  .updcard li::marker {
    color: var(--tx-green);
  }
  .updh {
    margin-top: 4px;
  }
  .updcmd {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 6px 6px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--bg);
  }
  .updcmd code {
    flex: 1;
    font: 12.5px "SF Mono", Menlo, monospace;
  }
  .updcard .acts {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 6px;
  }
  .updcard .grow {
    flex: 1;
  }
  .updcard .plain {
    border-color: transparent;
    background: transparent;
  }
  .mini {
    padding: 4px 10px;
    border: 1px solid var(--btn-line);
    border-radius: 4px;
    background: var(--btn);
    color: var(--fg);
  }
  .mini.pri {
    border-color: var(--pri-line);
    background: var(--pri-line);
    color: #fff;
  }
  .mini:hover:not(.pri) {
    background: var(--line);
  }
  .acts {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
</style>
