<script lang="ts">
  // FR-102/FR-119: the foot of the sidebar: allowance rings (usage.ts), Telegram, bell, theme and Settings.
  import { onMount } from "svelte";
  import { buildRings, orderRings, relativeTime, remaining, toneOf, validWindows, type UsageRing, type UsageRow, type UsageWindow } from "./usage";
  import Icon from "./Icon.svelte";
  import { i18n, loc, t } from "./i18n/state.svelte";
  import { keyText } from "./keys.svelte";
  import { GLYPH } from "./sidebar";

  export type FootProps = {
    rows: UsageRow[];
    installed: string[];
    accounts: { id: string; agent: string; name: string }[];
    active: { agent: string; login: string }[];
    simple: boolean;
    tg: any;
    unseen: number;
    bell: boolean;
    dark: boolean;
    showHint: boolean;
    resetHints: number;
    onbell: () => void;
    ontelegram: () => void;
    ontheme: () => void;
    onsettings: () => void;
    compact?: boolean; // FR-129 Ringkas (pen 197): one ring and its percent, no theme button
  };
  let { rows, installed, accounts, active, simple, tg, unseen, bell, dark, showHint, resetHints, onbell, ontelegram, ontheme, onsettings, narrow = false, compact = false }: FootProps & { narrow?: boolean } = $props();

  const HINT_KEY = "gembala.hint.usage";
  let hint = $state((() => { try { return localStorage.getItem(HINT_KEY) !== "done"; } catch { return true; } })());
  let lastReset = 0;
  $effect(() => {
    if (resetHints > lastReset) {
      lastReset = resetHints;
      hint = true;
      try { localStorage.removeItem(HINT_KEY); } catch {}
    }
  });
  const dismissHint = () => { hint = false; try { localStorage.setItem(HINT_KEY, "done"); } catch {} };
  let now = $state(Math.floor(Date.now() / 1000));
  let hovered = $state("");
  let pinned = $state("");
  let leaveTimer: ReturnType<typeof setTimeout> | undefined;
  let previous: string[] = [];
  const rings = $derived.by(() => {
    const ordered = orderRings(buildRings(installed, accounts, active, rows, now), previous);
    previous = ordered.map((r) => r.key);
    return ordered;
  });
  const shown = $derived(rings.slice(0, simple || narrow || compact ? 1 : rings.length > 3 && tg?.name && tg.state !== "off" ? 2 : 3));
  const hidden = $derived(rings.slice(shown.length));
  const selected = $derived(hovered || pinned);
  const selectedRing = $derived(rings.find((r) => r.key === selected));
  const firstData = $derived(rings.some((r) => r.row && !r.stale && r.window));
  const used = (r: UsageRing) => (r.left === null ? null : Math.round(100 - r.left));
  const shade = (tone: UsageRing["tone"]) => tone === "red" ? "var(--tx-red)" : tone === "yellow" ? "var(--dot-amber)" : tone === "green" ? "var(--tx-green)" : "var(--muted)";
  const hue = (agent: string) => `var(--tx-${({ omp: "purple", opencode: "blue" } as Record<string, string>)[agent] ?? agent})`;
  const name = (agent: string) => ({ claude: "Claude Code", codex: "Codex", omp: "Oh My Pi", opencode: "OpenCode", gemini: "Gemini CLI", commandcode: "Command Code", agy: "Antigravity CLI" })[agent as UsageRow["agent"]] ?? agent;
  const windowName = (kind: UsageWindow["kind"]) => kind === "5h" ? t("usage.fiveHours") : kind === "week" ? t("usage.week") : kind === "month" ? t("usage.month") : t("usage.day");
  const windowLabel = (w: UsageWindow) => !w.model ? windowName(w.kind) : w.kind === "week" ? t("usage.modelWeek", { model: w.model }) : `${w.model} · ${windowName(w.kind)}`;
  const staleNote = (row: UsageRow) => row.stale === "throttled" ? ` · ${t("usage.throttled")}` : row.stale === "last_run" ? ` · ${t("usage.lastRun")}` : "";
  const sourceName = (source: UsageRow["source"]) => source === "claude_oauth" ? t("usage.sourceClaudeOauth") : source === "claude_statusline" ? t(simple ? "usage.sourceClaudeSimple" : "usage.sourceClaude") : source === "agy_statusline" ? t("usage.sourceAgy") : source === "codex_footer" ? t("usage.sourceCodex") : source === "codex_app_server" ? t(simple ? "usage.sourceCodex" : "usage.sourceCodexServer") : source === "omp_cli" ? t("usage.sourceOmp") : t("usage.sourceGemini");
  const clock = (at: number) => new Date(at * 1000).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit", hour12: false });
  const resetAt = (at: number | null) => {
    if (!at) return t("usage.resetUnknown");
    const date = new Date(at * 1000);
    const when = date.toDateString() === new Date(now * 1000).toDateString()
      ? t("usage.atTime", { time: clock(at) }) : `${date.toLocaleDateString(loc(), { weekday: "short" })} ${clock(at)}`;
    return `${when} (${relativeTime(at, now, i18n.lang)})`;
  };
  const readAgo = (at: number) => {
    const secs = Math.max(0, now - at);
    return secs < 60 ? t("usage.secondsAgo", { n: secs }) : secs < 3600 ? t("usage.minutesAgo", { n: Math.floor(secs / 60) }) : t("usage.hoursAgo", { n: Math.floor(secs / 3600) });
  };
  const fallback = (agent: string) => agent === "commandcode" ? t("usage.noCommandCode") : agent === "agy" ? t("usage.noAgy") : agent === "opencode" ? t("usage.noOpenCode") : agent === "gemini" ? t("usage.noGemini") : agent === "omp" ? t("usage.noOmp") : t("usage.noData");
  const badge = (ring: UsageRing) => rings.filter((r) => r.agent === ring.agent).length > 1 ? ring.loginName.charAt(0).toUpperCase() : "";
  const stateText = (ring: UsageRing) => ring.left === null ? t(ring.stale ? "usage.stale" : "usage.noDataShort") : t("usage.left", { n: Math.round(ring.left) });
  const show = (key: string) => { clearTimeout(leaveTimer); hovered = key; };
  const leave = () => { leaveTimer = setTimeout(() => (hovered = ""), 160); };
  onMount(() => {
    const timer = setInterval(() => (now = Math.floor(Date.now() / 1000)), 30_000);
    const outside = (e: PointerEvent) => { if (!(e.target as Element).closest(".foot, .usage-card")) { pinned = ""; hovered = ""; } };
    document.addEventListener("pointerdown", outside);
    return () => { clearInterval(timer); clearTimeout(leaveTimer); document.removeEventListener("pointerdown", outside); };
  });
</script>

<nav class="foot" class:narrow aria-label={t("usage.rail")}>
  {#each shown as ring (ring.key)}
    <button class="ring" class:stale={ring.stale} aria-label={`${name(ring.agent)} ${ring.loginName}: ${stateText(ring)}`}
      aria-expanded={selected === ring.key} onpointerenter={() => show(ring.key)} onpointerleave={leave} onclick={() => (pinned = pinned === ring.key ? "" : ring.key)}>
      <span class="circle">
        <svg viewBox="0 0 24 24" aria-hidden="true"><circle class="track" cx="12" cy="12" r="10.5" class:unknown={ring.tone === "unknown"} />{#if used(ring) || (ring.row?.limited && !ring.stale)}<circle cx="12" cy="12" r="10.5" style:stroke={shade(ring.tone)} stroke-dasharray={`${(ring.row?.limited && !ring.stale ? 100 : used(ring)!) * 0.66} 66`} />{/if}</svg>
        {#if narrow && used(ring) !== null}<b class="num" style:color={shade(ring.tone)}>{used(ring)}</b>{:else}<span class="agent" style:color={hue(ring.agent)}>{GLYPH[ring.agent] ?? "•"}</span>{/if}
        {#if badge(ring)}<span class="login">{badge(ring)}</span>{/if}
      </span>
      {#if simple && !narrow && used(ring) !== null}<span class="pct">{t("side.quota", { n: used(ring)! })}</span>
      {:else if !narrow && (compact || !hidden.length) && used(ring) !== null}<span class="pct" class:near={ring.tone === "yellow"} class:out={ring.tone === "red"}>{used(ring)}%</span>{/if}
    </button>
  {/each}
  {#if hidden.length && !simple && !narrow && !compact}
    <button class="more" aria-label={t("usage.more", { n: hidden.length })} aria-expanded={selected === "more"}
      onpointerenter={() => show("more")} onpointerleave={leave} onclick={() => (pinned = pinned === "more" ? "" : "more")}>+{hidden.length}</button>
  {/if}
  <span class="gap"></span>
  {#if tg?.name && tg.state !== "off"}
    <button class="btn" class:good={tg.state === "on"} class:warn={tg.state !== "on"} title={tg.state === "on" ? t("side.tgOn", { bot: tg.bot || "bot" }) : t("side.tgOff")} aria-label={t("set.nav.telegram")} onclick={ontelegram}><Icon name="phone" size={14} /></button>
  {/if}
  <button class="btn bellbtn" class:on={bell} title={t("bell.title")} aria-label={unseen ? t("bell.ariaUnseen", { n: unseen }) : t("bell.title")} aria-expanded={bell} onclick={onbell}><Icon name="bell" size={14} />{#if unseen}<b>{unseen}</b>{/if}</button>
  {#if !compact}<button class="btn" title={t(dark ? "side.toLight" : "side.toDark")} aria-label={t(dark ? "side.toLight" : "side.toDark")} onclick={ontheme}><Icon name={dark ? "sun" : "moon"} size={14} /></button>{/if}
  <button class="btn" title={t("side.settingsTip", { key: keyText("Cmd+,") })} aria-label={t("set.title")} onclick={onsettings}><Icon name="gear" size={14} /></button>
</nav>

{#if hint && firstData && showHint && !selected && !narrow}
  <div class="usage-card hint" role="status">
    <b>{t("usage.hintTitle")}</b>
    <p>{t("usage.hintBody")}</p>
    <button onclick={dismissHint}>{t("helper.gotIt")}</button>
  </div>
{:else if selectedRing}
  <div class="usage-card" class:narrow onpointerenter={() => clearTimeout(leaveTimer)} onpointerleave={leave} role="dialog" tabindex="-1" aria-label={t("usage.cardTitle", { name: name(selectedRing.agent) })}>
    <b class="card-title"><span style:color={hue(selectedRing.agent)}>{GLYPH[selectedRing.agent] ?? "•"}</span> {t("usage.cardTitle", { name: name(selectedRing.agent) })}{#if !simple || badge(selectedRing)}<small>{simple ? selectedRing.loginName : t("usage.login", { name: selectedRing.loginName })}</small>{/if}</b>
    {#if selectedRing.row?.limited && !selectedRing.stale}<p class="limit">{t("usage.limited", { time: selectedRing.window?.resets_at ? resetAt(selectedRing.window.resets_at) : t("usage.resetUnknown") })}</p>{/if}
    {#if selectedRing.stale}<p class="quiet">{t(simple ? "usage.staleBodySimple" : "usage.staleBody", { name: name(selectedRing.agent) })}</p>
    {:else if !selectedRing.window}<p class="quiet">{fallback(selectedRing.agent)}</p>
    {:else}
      {#each validWindows(selectedRing.row!, now) as w (`${w.kind}:${w.model ?? ""}`)}
        {@const left = remaining(w)}
        <div class="window-row"><span><b>{windowLabel(w)}</b><strong>{t("usage.left", { n: Math.round(left) })}</strong></span><div class="bar"><i style:width={`${100 - left}%`} style:background={shade(toneOf(left, false))}></i></div><small>{w.resets_at ? t(simple ? "usage.fullAgain" : "usage.resets", { time: resetAt(w.resets_at) }) : t("usage.resetUnknown")}</small></div>
      {/each}
    {/if}
    {#if selectedRing.row?.plan}<div class="source plan">{t("usage.plan", { plan: selectedRing.row.plan })}</div>{/if}
    <div class="source">{selectedRing.row ? `${simple ? t("usage.readFrom") : t("usage.source")}: ${sourceName(selectedRing.row.source)} · ${readAgo(selectedRing.row.read_at)}${staleNote(selectedRing.row)}` : t("usage.sourceUnknown")}</div>
    {#if (simple || narrow) && hidden.length}{@render others()}{/if}
  </div>
{:else if selected === "more"}
  <div class="usage-card" onpointerenter={() => clearTimeout(leaveTimer)} onpointerleave={leave} role="dialog" tabindex="-1" aria-label={t("usage.moreTitle")}>
    <b>{t("usage.moreTitle")}</b>
    {@render others()}
  </div>
{/if}

{#snippet others()}
  {#each hidden as ring (ring.key)}<button class="more-row" onclick={() => { show(ring.key); pinned = ring.key; }}><span style:color={hue(ring.agent)}>{GLYPH[ring.agent] ?? "•"}</span> {name(ring.agent)}{ring.login !== "utama" ? ` · ${ring.loginName}` : ""}<small>{stateText(ring)}</small></button>{/each}
{/snippet}

<style>
  .foot {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    padding: 8px 8px 0;
    border-top: 1px solid var(--rail);
    color: var(--muted);
    font: 11px system-ui, -apple-system, sans-serif;
  }
  .foot.narrow {
    flex-direction: column;
    gap: 10px;
    padding: 8px 0 0;
    border: 0;
  }
  button {
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .gap {
    flex: 1;
  }
  .narrow .gap {
    display: none;
  }
  /* pen 58: folded, one ring stays: the login with the least left, as a number */
  .narrow .circle {
    width: 28px;
    height: 28px;
  }
  .narrow .circle svg {
    stroke-width: 2;
  }
  .num {
    font: 600 11px system-ui, -apple-system, sans-serif;
  }
  .ring {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 0;
    white-space: nowrap;
  }
  .circle {
    position: relative;
    display: grid;
    place-items: center;
    flex: none;
    width: 20px;
    height: 20px;
  }
  .circle svg {
    position: absolute;
    inset: 0;
    transform: rotate(-90deg);
    fill: none;
    stroke-width: 3;
  }
  .track {
    stroke: var(--rail);
  }
  .track.unknown {
    stroke: var(--muted);
    stroke-width: 2;
    stroke-dasharray: 2 3;
  }
  .stale {
    opacity: 0.7;
  }
  .agent {
    font-size: 10px;
    line-height: 1;
  }
  .login {
    position: absolute;
    right: -4px;
    bottom: -4px;
    min-width: 10px;
    border-radius: 6px;
    background: var(--card);
    color: var(--fg);
    font: 700 8px/11px system-ui, sans-serif;
  }
  .pct.near {
    color: var(--tx-amber);
  }
  .pct.out {
    color: var(--tx-red);
  }
  .more {
    padding: 2px;
  }
  .btn {
    display: flex;
    align-items: center;
    gap: 3px;
    margin: -4px;
    padding: 4px;
    border-radius: 5px;
  }
  .btn:hover,
  .btn.on,
  .more:hover {
    background: var(--line);
    color: var(--fg);
  }
  .btn b {
    color: var(--fg);
    font-weight: 600;
  }
  .btn.good {
    color: var(--tx-green);
  }
  .btn.warn {
    color: var(--tx-amber);
  }
  .ring:hover .circle,
  .ring[aria-expanded="true"] .circle {
    border-radius: 50%;
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .usage-card {
    position: fixed;
    left: 8px;
    bottom: 46px;
    z-index: 9;
    box-sizing: border-box;
    /* .side is its own stacking layer and the pane grid paints over it: a card wider than the sidebar is cut */
    width: min(272px, calc(var(--side-w, 288px) - 16px));
    max-width: calc(100vw - 16px);
    /* a very short window: the card scrolls instead of running past the top edge */
    max-height: calc(100vh - 60px);
    overflow-y: auto;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--card);
    color: var(--fg);
    box-shadow: 0 12px 30px rgba(0, 0, 0, 0.35);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .usage-card.narrow {
    width: 272px; /* the rail (z-index 4) is above the grid */
    left: 60px;
    bottom: 12px;
  }
  .card-title {
    display: flex;
    align-items: center;
    gap: 5px;
    margin-bottom: 9px;
  }
  .card-title small {
    margin-left: auto;
    color: var(--muted);
    font-weight: 400;
  }
  .window-row {
    margin-bottom: 8px;
  }
  .window-row > span {
    display: flex;
    justify-content: space-between;
    gap: 6px;
  }
  .window-row strong {
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }
  .window-row small {
    color: var(--muted);
    font-size: 10px;
  }
  .bar {
    height: 5px;
    margin: 4px 0 3px;
    overflow: hidden;
    border-radius: 3px;
    background: var(--line);
  }
  .bar i {
    display: block;
    height: 100%;
    border-radius: 3px;
  }
  .source {
    padding-top: 7px;
    border-top: 1px solid var(--line);
    color: var(--muted);
    font-size: 11px;
  }
  .source.plan {
    margin-bottom: 7px;
  }
  .quiet {
    margin: 0 0 8px;
    color: var(--muted);
    line-height: 1.4;
  }
  .limit {
    margin: 0 0 8px;
    color: var(--tx-red);
  }
  .hint {
    border-color: var(--tx-blue);
  }
  .hint p {
    margin: 6px 0 8px;
    line-height: 1.4;
  }
  .hint button {
    display: block;
    margin-left: auto;
    padding: 4px 9px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--bg);
    color: var(--fg);
  }
  .more-row {
    display: flex;
    gap: 6px;
    align-items: center;
    width: 100%;
    padding: 6px 0;
    text-align: left;
  }
  .more-row small {
    margin-left: auto;
    color: var(--muted);
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
</style>
