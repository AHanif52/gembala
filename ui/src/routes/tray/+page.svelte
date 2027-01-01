<script lang="ts">
  // FR-128 pen 195 (TECH 77.3): the panel under the menu bar icon, its own route so it doesn't run the main window
  // (layout, terminals). It never sends ui.focus: looking at it isn't looking at a pane. Answers use the same rules as a
  // pop up (popQuick/popChoices, pane.answer with its seq, popReady); anything else opens the pane in the main window.
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import AgentBox from "$lib/AgentBox.svelte";
  import { call } from "$lib/daemon";
  import { resolveLang } from "$lib/i18n";
  import { i18n, loc, t } from "$lib/i18n/state.svelte";
  import { blockedKind, popChoices, popQuick, popReady, trayRest, wordKey, type PopDialog } from "$lib/notice";
  import "$lib/theme.css";

  type Info = { status?: string; title?: string; pane_name?: string; agent?: string; reason?: string; status_at?: number; password?: boolean };
  type Dlg = PopDialog & { seq?: number };
  let infos = $state<Record<number, Info>>({});
  let dialogs = $state<Record<number, Dlg>>({});
  let failed = $state(0);
  /// messages waiting for your OK (FR-12), whole, and the icon's number the panel adds up to
  let msgs = $state<{ id: string; from: string; to: string; body: string }[]>([]);
  let total = $state(0);
  let loadSeq = 0;
  let muteUntil = $state(0);
  let now = $state(Date.now());
  let movedAt = $state(0);
  let err = $state("");

  const ids = $derived(Object.keys(infos).map(Number));
  const waiting = $derived(ids.filter((p) => infos[p].status === "blocked").sort((a, b) => (infos[a].status_at ?? 0) - (infos[b].status_at ?? 0)));
  const others = $derived(
    ids.filter((p) => infos[p].agent && infos[p].status !== "blocked").sort((a, b) => (infos[b].status_at ?? 0) - (infos[a].status_at ?? 0)).slice(0, 4),
  );
  const count = (s: string) => ids.filter((p) => infos[p].status === s).length;
  const name = (p: number) => infos[p].title || infos[p].pane_name || infos[p].agent || "shell";
  const clock = (s: number) => new Date(s * 1000).toLocaleTimeString(loc(), { hour: "2-digit", minute: "2-digit" });
  const since = (s = 0) => {
    const m = Math.max(0, Math.floor((now / 1000 - s) / 60));
    return m < 1 ? t("pop.justNow") : m < 60 ? t("tile.mins", { n: m }) : clock(s);
  };
  const kindOf = (p: number) => (infos[p].password || dialogs[p]?.password ? "password" : blockedKind(infos[p].reason));
  const muted = $derived(muteUntil * 1000 > now);
  const rest = $derived(trayRest(total, waiting.length + msgs.length));
  const sig = () => [...waiting.map((p) => `${p}:${dialogs[p]?.seq}`), ...msgs.map((m) => m.id)].join();

  async function load() {
    const my = ++loadSeq; // two loads can overlap: only the newest one is kept
    try {
      const list: number[] = await call("pane.list");
      const got: Record<number, Info> = await call("pane.infos", { panes: list });
      const next: Record<number, Info> = {};
      for (const p of list) if (got[p]) next[p] = got[p];
      const blocked = list.filter((p) => next[p].status === "blocked");
      const d = blocked.length ? ((await call("pane.dialogs", { panes: blocked }))?.panes ?? {}) : {};
      const [notes, m, info, n] = await Promise.all([
        call("notes.list").catch(() => []) as Promise<{ kind: string; seen: boolean }[]>,
        call("msg.list").catch(() => null),
        call("daemon.info").catch(() => null),
        invoke<number>("tray_count").catch(() => 0),
      ]);
      if (my !== loadSeq) return;
      const before = sig();
      infos = next;
      dialogs = d;
      msgs = (m?.pending ?? []).filter((x: any) => x.body).map((x: any) => ({ id: x.id, from: x.from, to: x.to, body: x.body }));
      failed = notes.filter((x) => x.kind === "failed" && !x.seen).length;
      muteUntil = info?.mute_until ?? 0;
      total = n;
      // the list under the cursor moved: answer buttons wait a moment (popReady)
      if (sig() !== before) movedAt = Date.now();
      err = "";
    } catch (e) {
      err = String(e);
    }
  }
  const go = (f: () => void) => popReady(movedAt, Date.now()) && f();
  const open = (pane?: number) => void invoke("tray_open", pane === undefined ? {} : { pane });
  const answer = (p: number, key: string) => go(() => void call("pane.answer", { pane: p, key, seq: dialogs[p]?.seq }).then(load, (e) => (err = String(e))));
  const mute = (until: number) => void call("notify.mute", { until }).then(load, () => {});
  const send = (id: string, method: "msg.approve" | "msg.reject") => go(() => void call(method, { id }).then(load, (e) => (err = String(e))));

  onMount(() => {
    void Promise.all([call("config.get"), invoke<string[]>("system_lang").catch(() => [])]).then(
      ([c, sys]) => (i18n.lang = resolveLang(c?.values?.ui?.language ?? "system", sys?.length ? sys : [...navigator.languages])),
      () => {},
    );
    const theme = (c: any) => {
      const want = c?.values?.ui?.theme ?? "system";
      document.documentElement.dataset.theme = want === "system" ? (matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark") : want;
    };
    void call("config.get").then(theme, () => {});
    void load();
    const shown = () => document.visibilityState === "visible";
    const un = listen<any>("daemon", ({ payload }) => {
      const e = payload?.event;
      // hidden, it waits: showing it again reloads (visibilitychange)
      if (shown() && (e === "pane.status" || e === "notes.changed" || e === "notify.mute" || e === "msg.event")) void load();
      if (e === "config.changed") theme(payload.params);
    });
    const unCount = listen<number>("tray-count", ({ payload }) => void (total = payload));
    const esc = (e: KeyboardEvent) => e.key === "Escape" && void invoke("tray_close");
    window.addEventListener("keydown", esc);
    // the window is hidden, not closed: refresh when it shows again, and the clock while it's up
    const vis = () => document.visibilityState === "visible" && void load();
    document.addEventListener("visibilitychange", vis);
    const tick = setInterval(() => (now = Date.now()), 15_000);
    return () => (
      un.then((f) => f()),
      unCount.then((f) => f()),
      window.removeEventListener("keydown", esc),
      document.removeEventListener("visibilitychange", vis),
      clearInterval(tick)
    );
  });
</script>

<main class="tray">
  <div class="bars">
    {#each [["tray.need", "blocked", count("blocked")], ["tray.work", "working", count("working")], ["tray.done", "done", count("done")], ["tray.fail", "failed", failed], ["tray.idle", "idle", count("idle")]] as const as [k, cls, n] (k)}
      <span class="bar {cls}"><i></i><small>{t(k, { n })}</small></span>
    {/each}
  </div>

  <!-- the counts and the footer stay put; only the list scrolls -->
  <div class="mid">
    {#each waiting as p (p)}
      {@const d = dialogs[p]}
      {@const kind = kindOf(p)}
      {@const quick = kind === "permission" ? popQuick(d) : null}
      {@const choices = kind === "answer" ? popChoices(d) : null}
      <div class="card wait">
        <div class="top">
          <AgentBox agent={infos[p].agent ?? ""} dot="blocked" big />
          <span class="txt"><b>{name(p)}</b><small>{t(wordKey(kind))}</small></span>
          <span class="age">{since(infos[p].status_at)}</span>
        </div>
        {#if quick}<pre class="box">{d?.ask}</pre>
        {:else if choices}
          <p class="q">{d?.question}</p>
          <div class="opts">
            {#each choices as o (o.key)}<button class="opt" onclick={() => answer(p, o.key)}><span>{o.key}</span>{o.label.replace(/^\d+\.\s*/, "")}</button>{/each}
          </div>
        {/if}
        <div class="acts">
          <button class="plain" onclick={() => open(p)}>{t(kind === "password" ? "pop.openTerminal" : "pop.openPane")}</button>
          <span class="grow"></span>
          {#if quick}
            <button class="btn" onclick={() => answer(p, quick.no)}>{t("msg.reject")}</button>
            <button class="btn pri" onclick={() => answer(p, quick.yes)}>{t("pop.allowOnce")}</button>
          {/if}
        </div>
      </div>
    {/each}

    {#each msgs as m (m.id)}
      <div class="card wait">
        <div class="top">
          <AgentBox dot="approve" big />
          <span class="txt"><b>{t("pop.msgFromTo", { from: m.from, to: m.to })}</b><small>{t("notice.approve")}</small></span>
        </div>
        <blockquote class="box msg">{m.body}</blockquote>
        <div class="acts">
          <span class="grow"></span>
          <button class="btn" onclick={() => send(m.id, "msg.reject")}>{t("msg.reject")}</button>
          <button class="btn pri" onclick={() => send(m.id, "msg.approve")}>{t("pop.send")}</button>
        </div>
      </div>
    {/each}

    {#if rest}
      <button class="more" onclick={() => open()}>{t("tray.rest", { n: rest })}</button>
    {:else if !waiting.length && !msgs.length}
      <p class="empty">{t("tray.none")}</p>
    {/if}

    {#if others.length}
      <div class="list">
        {#each others as p (p)}
          <button class="row" onclick={() => open(p)}>
            <AgentBox agent={infos[p].agent ?? ""} dot={infos[p].status === "working" ? "working" : infos[p].status === "done" ? "done" : "idle"} />
            <span class="txt"><b>{name(p)}</b><small>{t(infos[p].status === "working" ? "tray.working" : infos[p].status === "done" ? "tray.doneAt" : "tray.quiet")}</small></span>
            <span class="age">{since(infos[p].status_at)}</span>
          </button>
        {/each}
      </div>
    {/if}

    {#if err}<p class="err" role="alert">{err}</p>{/if}
  </div>

  <footer>
    {#if muted}
      <button class="plain" onclick={() => mute(0)}>{t("tray.mutedUntil", { time: clock(muteUntil) })}</button>
    {:else}
      <button class="plain" onclick={() => mute(Math.floor(Date.now() / 1000) + 3600)}>{t("tray.mute")}</button>
    {/if}
    <span class="grow"></span>
    <button class="btn" onclick={() => open()}>{t("tray.open")}</button>
  </footer>
</main>

<style>
  :global(html, body) {
    margin: 0;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .tray {
    display: flex;
    flex-direction: column;
    gap: 12px;
    box-sizing: border-box;
    height: 100vh;
    padding: 14px;
  }
  .mid {
    display: flex;
    flex: 1;
    min-height: 0;
    flex-direction: column;
    gap: 12px;
    overflow-y: auto;
  }
  .mid > :global(*) {
    flex-shrink: 0;
  }
  .bars {
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    gap: 4px;
  }
  .bar {
    display: flex;
    flex-direction: column;
    gap: 6px;
    color: var(--c);
  }
  .bar i {
    height: 4px;
    border-radius: 2px;
    background: var(--c);
  }
  .bar small {
    font-size: 11px;
    white-space: nowrap;
  }
  .blocked {
    --c: var(--dot-amber);
  }
  .working {
    --c: var(--tx-blue);
  }
  .done {
    --c: var(--tx-green);
  }
  .failed {
    --c: var(--tx-red);
  }
  .idle {
    --c: var(--muted);
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
  }
  .card.wait {
    border-color: color-mix(in srgb, var(--dot-amber) 45%, var(--line));
    background: color-mix(in srgb, var(--dot-amber) 7%, var(--card));
  }
  .top,
  .row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }
  .txt {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: 2px;
  }
  .txt b {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .txt small,
  .age,
  .empty {
    color: var(--muted);
  }
  .age {
    font-size: 12px;
    white-space: nowrap;
  }
  .empty {
    margin: 4px 0;
  }
  .box {
    max-height: 120px;
    margin: 0;
    padding: 8px 10px;
    overflow-y: auto;
    border-radius: 6px;
    background: var(--bg);
    font: 12px ui-monospace, monospace;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .box.msg {
    font: inherit;
  }
  .more {
    padding: 10px 12px;
    border: 1px dashed color-mix(in srgb, var(--dot-amber) 45%, var(--line));
    border-radius: 10px;
    background: none;
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .q {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .opts {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .opt {
    display: flex;
    gap: 10px;
    padding: 7px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .opt span {
    color: var(--muted);
  }
  .list {
    border: 1px solid var(--line);
    border-radius: 10px;
  }
  .row {
    width: 100%;
    padding: 10px 12px;
    border: 0;
    border-bottom: 1px solid var(--line);
    background: none;
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .row:last-child {
    border-bottom: 0;
  }
  .row:hover {
    background: color-mix(in srgb, var(--fg) 4%, transparent);
  }
  .acts,
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .grow {
    flex: 1;
  }
  .plain {
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
  }
  .plain:hover {
    color: var(--fg);
  }
  .btn {
    padding: 5px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .btn.pri {
    border-color: var(--need-btn);
    background: var(--need-btn);
    color: var(--need-fg);
    font-weight: 600;
  }
  .err {
    margin: 0;
    color: var(--tx-red);
    font-size: 12px;
  }
</style>
