<script lang="ts">
  // FR-119 item 4 (pen 58, 59): the folded sidebar. Initials and dots; resting on one shows what is inside, and a
  // question can be opened from there.
  import { onDestroy } from "svelte";
  import AgentBox from "./AgentBox.svelte";
  import Icon from "./Icon.svelte";
  import NeedStrip from "./NeedStrip.svelte";
  import SideFoot, { type FootProps } from "./SideFoot.svelte";
  import type { NeedRow } from "./attention";
  import type { Snap } from "./harness";
  import { t as tt, tn as ttn, tOr } from "./i18n/state.svelte";
  import { combo, isMac } from "./keys.svelte";
  import type { RTab } from "./recipe-builder";
  import type { HostState } from "./remote";
  import { initials, type Tab, type Ws } from "./sidebar";
  import { needsUser, ownerDot } from "./subtabs";

  let { wss, at, meta, hostGroups, hostState, runs, needList, rtabs, showKey, full, simple, now, updNew, foot, fn, onunfold }: {
    wss: Ws[];
    at: { ws: number; tab: number };
    meta: Record<number, any>;
    hostGroups: { key: string; name: string }[];
    hostState: Record<string, HostState>;
    runs: Record<string, Snap>;
    needList: NeedRow[];
    rtabs: RTab[];
    showKey: string | null;
    full: boolean;
    simple: boolean;
    now: number;
    updNew: boolean;
    foot: FootProps;
    fn: Record<string, (...a: any[]) => any>;
    onunfold: (updateCard: boolean) => void;
  } = $props();
  // svelte-ignore state_referenced_locally
  const { acctOf, ago, asDot, boxDot, dotOf, goNeed, helperDot, needCountIn, needIcon, needSub, needTitle, needWho, newTask, openFlow, openPalette, openTab, paneAgent, paneCut, rowEnd, rowParams, sendNow, showRecipe, tabMenu, tabStatus, title, wsMenu } = fn;

  /// what the cursor (or the keyboard) rests on: everything that waits, a workspace, or a tab
  type Peek = { kind: "need" } | { kind: "ws"; wi: number } | { kind: "tab"; wi: number; t: Tab };
  let peek = $state<Peek | null>(null);
  let from = $state(0); // top of the row it belongs to
  let height = $state(0);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const stay = () => clearTimeout(timer);
  const leave = () => (stay(), (timer = setTimeout(() => (peek = null), 180)));
  const rest = (p: Peek) => (e: Event) => (stay(), (peek = p), (from = (e.currentTarget as HTMLElement).getBoundingClientRect().top));
  const over = (p: Peek) => ({ onpointerenter: rest(p), onpointerleave: leave, onfocus: rest(p), onblur: leave });
  onDestroy(stay);

  const kidsOf = (w: Ws, t: Tab) => w.tabs.filter((x) => x.parent === t.id);
  const dotWith = (w: Ws, t: Tab) => boxDot(t.focus, ownerDot(asDot(tabStatus(t)), kidsOf(w, t).map(helperDot)));
  const go = (wi: number, t: Tab) => ((peek = null), openTab(wi, t));
  const asks = (t: Tab) => needList.find((r) => r.pane === t.focus && r.group === 1);
  const code = (t: Tab) => [simple ? "" : meta[t.focus]?.name, acctOf(t.focus)].filter((x) => x && x !== title(t)).join(" · ");
</script>

{#snippet end(p: number)}
  {@const r = rowEnd(p, true)}
  <span class="end {r.st}">{r.text}</span>
{/snippet}

{#snippet dots(tabs: Tab[])}
  {#if tabs.length}<span class="dots">{#each tabs.slice(0, 5) as t (t.id)}<i class={paneCut(t.focus) ? "cut" : boxDot(t.focus, helperDot(t))}></i>{/each}</span>{/if}
{/snippet}

<!-- the tabs inside a peek card: one that waits gets its own box with the button, the rest a line each -->
{#snippet inside(wi: number, tabs: Tab[])}
  {#each tabs.filter((t) => asks(t)) as t (t.id)}
    {@const r = asks(t)!}
    <NeedStrip rows={[r]} {simple} nextKey={needList[0] === r ? combo("pane.attention.next") : ""} titleOf={needTitle} whoOf={needWho} iconOf={needIcon} {dotOf} paramsOf={rowParams} subOf={needSub}
      ageOf={(a) => ago(now - a)} onneed={(x) => ((peek = null), goNeed(x))} onsend={sendNow} />
  {/each}
  {#each tabs.filter((t) => !asks(t)) as t (t.id)}
    <button class="line" onclick={() => go(wi, t)}>
      <AgentBox agent={paneAgent(t.focus)} dot={paneAgent(t.focus) ? boxDot(t.focus, helperDot(t)) : ""} big off={paneCut(t.focus)} />
      <span class="who"><span>{title(t)}</span>{#if code(t)}<small>{code(t)}</small>{/if}</span>{@render end(t.focus)}
    </button>
  {/each}
{/snippet}

<!-- FR-129 (2), (4): the empty part has the sidebar menu (unfold from there too); never the webview's -->
<aside class="rail" class:full={full || !isMac} aria-label={tt("menu.tab")}
  oncontextmenu={(e) => (e.preventDefault(), !(e.target as Element).closest("button, [role='button']") && fn.sideMenu(e))}>
  <div class="grab" data-tauri-drag-region></div>
  <button class="btn" title={`${tt("hn.newTask")} ${combo("task.new")}`} aria-label={tt("hn.newTask")} onclick={newTask}><Icon name="plus" size={15} /></button>
  <button class="btn" title={`${tt("side.find")} ${combo("tab.search")}`} aria-label={tt("side.find")} onclick={openPalette}><Icon name="search" size={14} /></button>
  {#if needList.length}
    <button class="need" aria-label={tt("need.inWs", { n: needList.length })} onclick={() => ((peek = null), goNeed(needList[0]))} {...over({ kind: "need" })}><Icon name="hand" /><b>{needList.length}</b></button>
  {/if}
  <div class="list">
    {#each hostGroups as g (g.key)}
      {#if g.key}
        {@const st = hostState[g.key]}
        <span class="sep"></span>
        <span class="host" class:lost={st !== "ok"} title={`${g.name} · ${st === "ok" ? tt("host.on") : st === "connecting" ? tt("host.connecting") : st === "outdated" ? tt("host.outdated") : tt("side.cut")}`}><Icon name={st === "ok" ? "server" : "cut"} size={11} /><i></i></span>
      {/if}
      {#each wss as w, wi (w.id)}
        {#if (w.host ?? "") === g.key}
          {@const roots = w.tabs.filter((t) => !t.parent)}
          <button class="ws" aria-expanded={!w.collapsed} aria-label={[w.name, needCountIn(wi) ? tt("need.inWs", { n: needCountIn(wi) }) : ""].filter(Boolean).join(", ")}
            onclick={() => (w.collapsed = !w.collapsed)} oncontextmenu={(e) => wsMenu(e, wi)} {...over({ kind: "ws", wi })}>
            <span><i class="sw {w.color ?? ''}"></i><b>{initials(w.name) || "·"}</b></span>
            {#if w.collapsed}{@render dots(w.tabs)}{/if}
          </button>
          {#if !w.collapsed}
            {#each roots as t (t.id)}
              {@const on = !showKey && at.ws === wi && w.tabs[at.tab]?.id === t.id}
              {@const ag = paneAgent(t.focus)}
              {@const dot = dotWith(w, t)}
              <button class="tab" class:on aria-current={on ? "true" : undefined} aria-label={title(t)} onclick={() => go(wi, t)} oncontextmenu={(e) => tabMenu(e, wi, t)} {...over({ kind: "tab", wi, t })}>
                <span class="box" class:off={paneCut(t.focus)}>{#if ag && initials(title(t))}{initials(title(t))}{:else}<Icon name="terminal" size={13} />{/if}{#if (ag || dot !== "idle") && !paneCut(t.focus)}<i class="dot {dot}"></i>{/if}</span>
                {@render dots(kidsOf(w, t))}
              </button>
            {/each}
            {#if runs[w.id]}<button class="tab" title={`${runs[w.id].name} · ${tOr(`hn.state.${runs[w.id].state}`, runs[w.id].state)}`} aria-label={runs[w.id].name} onclick={() => openFlow(wi)}><span class="box"><Icon name="workflow" size={13} /></span></button>{/if}
            {#each rtabs.filter((r) => r.ws === w.id) as r (r.key)}<button class="tab" class:on={showKey === r.key} title={r.name || tt("rb.newName")} aria-label={r.name || tt("rb.newName")} onclick={() => showRecipe(r.key, wi)}><span class="box"><Icon name="plan" size={13} /></span></button>{/each}
          {/if}
        {/if}
      {/each}
    {/each}
  </div>
  {#if updNew}<button class="btn upd" title={tt("side.update")} aria-label={tt("side.update")} onclick={() => onunfold(true)}><Icon name="up" size={14} /></button>{/if}
  <SideFoot {...foot} narrow />
</aside>
<div class="grip" title={tt("side.unfold", { key: combo("tab.sidebar") })} ondblclick={() => onunfold(false)} role="presentation"></div>

{#if peek && (peek.kind !== "need" || needList.length)}
  <div class="peek" bind:clientHeight={height} style:top="{Math.max(8, Math.min(from - 6, innerHeight - height - 10))}px" role="group" aria-label={peek.kind === "need" ? tt("side.needsYou") : peek.kind === "ws" ? wss[peek.wi]?.name : title(peek.t)}
    onpointerenter={stay} onpointerleave={leave} onfocusin={stay} onfocusout={leave}>
    {#if peek.kind === "need"}
      <div class="head"><b>{tt("side.needsYou")}</b></div>
      <NeedStrip rows={needList} {simple} nextKey={combo("pane.attention.next")} titleOf={needTitle} whoOf={needWho} iconOf={needIcon} {dotOf} paramsOf={rowParams} subOf={needSub}
        ageOf={(a) => ago(now - a)} onneed={(r) => ((peek = null), goNeed(r))} onsend={sendNow} />
    {:else if peek.kind === "ws"}
      {@const w = wss[peek.wi]}
      {#if w}
        <div class="head"><b>{w.name}</b><small>{ttn("side.tabs", w.tabs.length)}</small></div>
        {@render inside(peek.wi, w.tabs)}
      {/if}
    {:else}
      {@const w = wss[peek.wi]}
      {@const t = peek.t}
      {#if w?.tabs.includes(t)}
        {@const kids = kidsOf(w, t)}
        {@const subs = simple ? 0 : (meta[t.focus]?.subagents ?? 0)}
        <div class="head"><b>{title(t)}</b><small>{code(t)}</small>{@render end(t.focus)}</div>
        {@render inside(peek.wi, asks(t) ? [t, ...kids] : kids)}
        {#if subs}<div class="subs" class:sep2={kids.length}><Icon name="bot" size={13} />{ttn("rel.subagents", subs)}</div>{/if}
      {/if}
    {/if}
  </div>
{/if}

<style>
  .rail {
    position: fixed;
    inset: 0 auto 0 0;
    z-index: 4;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    width: 48px;
    padding: 40px 0 10px;
    background: var(--side);
    color: var(--fg);
    font: 11px system-ui, -apple-system, sans-serif;
    -webkit-user-select: none;
    user-select: none;
  }
  .rail.full {
    padding-top: 10px;
  }
  .grab {
    position: absolute;
    inset: 0 0 auto 0;
    height: 36px;
  }
  .full .grab {
    display: none;
  }
  .grip {
    position: fixed;
    top: 0;
    bottom: 0;
    left: 45px;
    z-index: 4;
    width: 5px;
  }
  button {
    border: 0;
    padding: 0;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .btn {
    display: grid;
    place-items: center;
    flex: none;
    width: 28px;
    height: 24px;
    border-radius: 6px;
    color: var(--muted);
  }
  .btn:hover {
    background: var(--line);
    color: var(--fg);
  }
  .btn.upd {
    color: var(--tx-green);
  }
  .need {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: center;
    gap: 4px;
    min-width: 36px;
    height: 26px;
    margin: 2px 0;
    border-radius: 7px;
    background: var(--need-btn);
    color: var(--need-fg);
    font-size: 12px;
  }
  b {
    font-weight: 600;
  }
  .list {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    width: 100%;
    min-height: 0;
    overflow: hidden auto;
    scrollbar-width: none;
  }
  .ws {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    width: 100%;
    padding: 5px 0 3px;
  }
  .ws > span:first-child {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .ws:hover b {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .sw {
    width: 6px;
    height: 6px;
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
  .tab {
    position: relative;
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    width: 100%;
    padding: 1px 0;
  }
  .box {
    position: relative;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 7px;
    background: var(--field);
    font-weight: 600;
  }
  .box :global(svg),
  .box.off {
    color: var(--muted);
  }
  .tab:hover .box,
  .tab.on .box {
    background: color-mix(in srgb, var(--fg) 20%, var(--side));
  }
  .tab.on::before {
    content: "";
    position: absolute;
    left: 0;
    top: 5px;
    width: 3px;
    height: 20px;
    border-radius: 0 2px 2px 0;
    background: var(--fg);
  }
  .dot {
    position: absolute;
    right: -4px;
    bottom: -3px;
    box-sizing: border-box;
    width: 11px;
    height: 11px;
    border: 1.5px solid var(--side);
    border-radius: 50%;
  }
  .dots {
    display: flex;
    gap: 3px;
  }
  .dots i {
    width: 5px;
    height: 5px;
    border-radius: 50%;
  }
  i.idle { background: var(--dot-idle); }
  i.blocked { background: var(--dot-amber); }
  i.approve { background: var(--tx-purple); }
  i.working { background: var(--tx-blue); }
  i.done { background: var(--tx-green); }
  i.stuck { background: var(--tx-red); }
  i.cut { box-shadow: inset 0 0 0 1px var(--dot-idle); }
  .sep {
    flex: none;
    width: 24px;
    height: 1px;
    margin: 4px 0;
    background: var(--rail);
  }
  .host {
    display: flex;
    flex: none;
    align-items: center;
    gap: 4px;
    height: 16px;
    color: var(--muted);
  }
  .host i {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--tx-green);
  }
  .host.lost {
    color: var(--tx-red);
  }
  .host.lost i {
    display: none;
  }

  .peek {
    --row: var(--card);
    position: fixed;
    left: 56px;
    z-index: 8;
    display: flex;
    flex-direction: column;
    gap: 8px;
    box-sizing: border-box;
    width: 300px;
    max-width: calc(100vw - 64px);
    max-height: calc(100vh - 20px);
    overflow-y: auto;
    padding: 12px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--card);
    color: var(--fg);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.4);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .peek :global(.need) {
    margin: 0;
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }
  .head b {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 14px;
  }
  small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    font-size: 11px;
  }
  .end {
    flex: none;
    margin-left: auto;
    color: var(--muted);
    font-size: 11px;
    white-space: nowrap;
  }
  .end.blocked { color: var(--tx-amber); }
  .end.approve { color: var(--tx-purple); }
  .end.working { color: var(--tx-blue); }
  .end.done { color: var(--tx-green); }
  .end.stuck { color: var(--tx-red); }
  .line {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 3px 10px;
    border-radius: 6px;
    text-align: left;
  }
  .line:hover {
    background: var(--field);
    --row: var(--field);
  }
  .who {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .who > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .subs {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 0 10px;
    color: var(--muted);
    font-size: 11px;
  }
  .subs.sep2 {
    padding-top: 9px;
    border-top: 1px solid var(--rail);
  }
</style>
