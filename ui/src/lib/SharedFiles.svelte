<script lang="ts">
  // FR-131 (pen 319): one pane's shared files, who changed which lines, and a message to both that the user sends.
  import AgentBox from "./AgentBox.svelte";
  import Icon from "./Icon.svelte";
  import { call } from "./daemon";
  import { t, tn } from "./i18n/state.svelte";
  import { count, rows, spans, type Claim, type SharedFile } from "./shared";

  let { pane, rev, branch = "", width, now, nameOf, agentOf, ago, onmute, onsplit, onsend, onclose }: {
    pane: number;
    rev: SharedFile[] | undefined; // what the daemon last said: a change = read the diffs again
    branch?: string;
    width: number;
    now: number;
    nameOf: (pane: number) => string;
    agentOf: (pane: number) => string;
    ago: (ms: number) => string;
    onmute: (path: string) => void;
    onsplit: () => void;
    onsend: (panes: number[], text: string) => Promise<string>; // "" = sent
    onclose: () => void;
  } = $props();

  const HUES = ["var(--tx-blue)", "var(--tx-purple)", "var(--tx-green)", "var(--tx-amber)"];
  let files = $state.raw<SharedFile[] | null>(null);
  let pick = $state(""); // path the user opened; "" = the first one
  let typed = $state<Record<string, string>>({}); // message per file, once edited
  let error = $state("");
  let busy = $state(false);

  $effect(() => {
    const [p, r] = [pane, rev];
    if (!r?.length) return void (files = []);
    let on = true;
    call("files.shared", { pane: p }).then((x) => on && (files = x?.files ?? []), () => on && (files = r));
    return () => void (on = false);
  });

  const list = $derived([...(files ?? [])].sort((a, b) => Number(!a.overlap.length) - Number(!b.overlap.length)));
  const open = $derived(list.find((f) => f.path === pick) ?? list[0]);
  const draft = (f: SharedFile) => (f.overlap.length ? t("share.msg", { file: f.path, lines: spans(f.overlap, t("share.to")) }) : t("share.msgCalm", { file: f.path }));
  const total = (f: SharedFile) => Math.max(f.lines ?? 0, ...f.who.flatMap((c) => c.ranges.map((r) => r[1])), 1);
  const at = (f: SharedFile, [a, b]: [number, number]) => `left:${((a - 1) / total(f)) * 100}%;width:max(3px, ${((b - a + 1) / total(f)) * 100}%)`;
  const hue = (i: number) => HUES[i % HUES.length];
  const guess = (f: SharedFile) => f.who.find((c: Claim) => !c.sure);

  async function send() {
    if (!open || busy) return;
    busy = true;
    error = await onsend(open.who.map((c) => c.pane), typed[open.path] ?? draft(open));
    busy = false;
    if (!error) onclose();
  }
</script>

<aside class="share" style:width="{width}px" aria-label={t("share.title")}>
  <header>
    <b>{t("share.title")}</b>
    {#if branch}<span class="br"><Icon name="branch" />{branch}</span>{/if}
    <span class="grow"></span>
    <button class="ico" aria-label={t("common.close")} title={t("common.close")} onclick={onclose}><Icon name="x" size={14} /></button>
  </header>
  <div class="files">
    {#if files && !list.length}<p class="none">{t("share.none")}</p>{/if}
    {#each list as f (f.path)}
      {@const on = f === open}
      {@const g = guess(f)}
      <section class:on>
        <button class="file" aria-expanded={on} onclick={() => (pick = f.path)}>
          <Icon name={on ? "down" : "right"} />
          <code>{f.path}</code>
          {#if f.overlap.length}<span class="hot">{tn("share.meet", count(f.overlap))}</span>{:else}<span>{t("share.apart")}</span>{/if}
        </button>
        <div class="who">
          {#each f.who as c, i (c.pane)}
            <span class="one"><i style:background={hue(i)}></i><AgentBox agent={agentOf(c.pane)} /><b>{nameOf(c.pane)}</b>
              {#if !c.sure}<em>{t("share.guess")}</em>{/if}
              <small>{c.ranges.length ? `${tn("share.parts", c.ranges.length)}, ` : ""}{t("share.ago", { t: ago(now - c.at * 1000) })}</small></span>
          {/each}
          {#if g}<p>{t("share.why", { agent: nameOf(g.pane) })}</p>{/if}
        </div>
        {#if on}
          <div class="map" role="img" aria-label={f.overlap.length ? t("share.lines", { lines: spans(f.overlap, t("share.to")) }) : t("share.apart")}>
            {#each f.who as c, i (c.pane)}<div class="lane">{#each c.ranges as r (r[0])}<i style={at(f, r)} style:background={hue(i)}></i>{/each}</div>{/each}
            {#each f.overlap as r (r[0])}<i class="box" style={at(f, r)}></i>{/each}
          </div>
          <div class="scale"><span>1</span>{#if f.overlap.length}<span class="hot">{spans(f.overlap, t("share.to"))}</span>{/if}<span>{total(f)}</span></div>
          {@const diff = rows(f.diff ?? "", f.who)}
          {#if diff.length}
            <div class="diff">
              {#each diff as r, k (k)}
                {#if r.t === "@"}<span class="gap">⋯</span>{:else}
                  <span class="l" style:--who={r.by.length ? hue(r.by[0]) : "transparent"} style:--also={r.by.length ? hue(r.by[r.by.length - 1]) : "transparent"} title={r.by.map((i) => nameOf(f.who[i].pane)).join(", ") || undefined}>
                    <small>{r.n}</small><b class:add={r.t === "+"} class:del={r.t === "-"}>{r.t}</b><code>{r.s}</code></span>
                {/if}
              {/each}
            </div>
          {/if}
        {/if}
      </section>
    {/each}
  </div>
  {#if open}
    <footer>
      <label for="share-msg">{t("share.msgFor")}</label>
      <textarea id="share-msg" rows="3" spellcheck="false" value={typed[open.path] ?? draft(open)} oninput={(e) => open && (typed[open.path] = e.currentTarget.value)}></textarea>
      {#if error}<p class="err" role="alert">{error}</p>{/if}
      <div class="acts">
        <button class="link" onclick={() => open && onmute(open.path)}>{t("share.muteFile")}</button>
        <span class="grow"></span>
        <button title={t("share.splitTip")} onclick={onsplit}><Icon name="branch" />{t("share.split")}</button>
        <button class="pri" disabled={busy || !(typed[open.path] ?? draft(open)).trim()} onclick={send}>{t("share.send")}</button>
      </div>
    </footer>
  {/if}
</aside>

<style>
  .share { position: fixed; inset: 0 0 0 auto; z-index: 5; display: flex; flex-direction: column; min-width: 360px; border-left: 1px solid var(--line); background: var(--bg); color: var(--fg); font: 13px system-ui, -apple-system, sans-serif; box-shadow: -8px 0 24px #0002; }
  header { display: flex; align-items: center; gap: 10px; min-height: 46px; padding: 0 12px; border-bottom: 1px solid var(--line); }
  header b { font-size: 14px; }
  .br { display: inline-flex; align-items: center; gap: 5px; min-width: 0; overflow: hidden; color: var(--muted); white-space: nowrap; text-overflow: ellipsis; }
  .grow { flex: 1; }
  button { border: 0; border-radius: 6px; background: none; color: inherit; font: inherit; cursor: pointer; }
  button:focus-visible, textarea:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .ico { display: grid; place-items: center; width: 26px; height: 26px; color: var(--muted); }
  .ico:hover { color: var(--fg); background: var(--card); }
  .files { flex: 1; min-height: 0; display: grid; align-content: start; gap: 12px; padding: 12px; overflow: auto; }
  .none { margin: 0; color: var(--muted); }
  section { min-width: 0; overflow: hidden; border: 1px solid var(--line); border-radius: 10px; background: var(--card); }
  .file { display: flex; align-items: center; gap: 10px; width: 100%; min-height: 38px; padding: 6px 12px; border-radius: 0; border-bottom: 1px solid var(--line); text-align: left; }
  .file > :global(svg) { flex: none; color: var(--muted); }
  .file code { flex: 1; min-width: 0; overflow-wrap: anywhere; font: 12px "SF Mono", Menlo, monospace; }
  .file span { flex: none; color: var(--muted); font-size: 12px; }
  .file .hot, .scale .hot { color: var(--tx-amber); }
  .who { display: grid; gap: 8px; padding: 12px; }
  .one { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .one > i { flex: none; width: 10px; height: 10px; border-radius: 3px; }
  .one b { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
  .one small { margin-left: auto; flex: none; color: var(--muted); font-size: 12px; }
  .one em { flex: none; padding: 1px 6px; border: 1px dashed var(--muted); border-radius: 5px; color: var(--muted); font: 11px system-ui, sans-serif; }
  .who p { margin: 0; color: var(--muted); font-size: 12px; line-height: 1.45; }
  .map { position: relative; display: grid; gap: 6px; margin: 2px 12px 0; padding: 4px 0; }
  .lane { position: relative; height: 8px; border-radius: 2px; background: var(--rail); }
  .lane i, .box { position: absolute; top: 0; height: 100%; border-radius: 2px; }
  .box { box-sizing: border-box; border: 2px solid var(--dot-amber); border-radius: 4px; }
  .scale { display: flex; justify-content: space-between; gap: 8px; padding: 4px 12px 12px; color: var(--muted); font-size: 12px; font-variant-numeric: tabular-nums; }
  .diff { max-height: 46vh; overflow: auto; border-top: 1px solid var(--line); background: var(--bg); font: 12px/22px "SF Mono", Menlo, monospace; }
  .l { display: flex; gap: 12px; min-width: max-content; padding-right: 12px; border-left: 3px solid var(--who); background: color-mix(in srgb, var(--also) 9%, transparent); }
  .l small { flex: none; width: 44px; color: var(--muted); font: inherit; text-align: right; user-select: none; }
  .l b { flex: none; width: 1ch; font-weight: 400; }
  .l code { font: inherit; white-space: pre; }
  .add { color: var(--tx-green); }
  .del { color: var(--tx-red); }
  .gap { display: block; padding-left: 36px; color: var(--muted); }
  footer { display: grid; gap: 8px; padding: 12px; border-top: 1px solid var(--line); }
  footer label { color: var(--muted); font-size: 12px; }
  textarea { box-sizing: border-box; width: 100%; padding: 9px 12px; border: 1px solid var(--line); border-radius: 8px; background: var(--card); color: var(--fg); font: 13px/1.5 system-ui, sans-serif; resize: vertical; }
  .err { margin: 0; color: var(--tx-red); }
  .acts { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .acts button { display: inline-flex; align-items: center; gap: 6px; min-height: 30px; padding: 0 12px; }
  .acts button:not(.link):not(.pri) { border: 1px solid var(--btn-line); background: var(--btn); }
  .acts .link { padding: 0 4px; color: var(--muted); }
  .acts .link:hover { color: var(--fg); }
  .acts .pri { background: var(--pri-line); color: #fff; font-weight: 600; }
  .acts .pri:disabled { opacity: 0.5; cursor: default; }
</style>
